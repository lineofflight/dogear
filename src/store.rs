//! Where a ledger lives. An agent session's is a small file of its own,
//! under `$XDG_STATE_HOME/dogear/sessions`, else
//! `~/.local/state/dogear/sessions`, found by the session id the agent
//! gives its commands, so it follows the session wherever it is resumed.
//! Inside Herdr the file is mirrored to the terminal's `herdr.dogear`
//! label, through `hc`: Herdr's Dogear list shows the label and
//! dismisses dogears from it, and another session hands a dogear over by
//! adding to it, so every read applies what changed on the label since
//! the session last mirrored to it. A second label, `herdr.dogear.mirror`,
//! says which session that was and what it left, so the next session in
//! the terminal takes what was handed over and none of the last one's.
//! When the session's agent goes, `dogear mcp` takes its dogears off the
//! label, and the file keeps them.
//!
//! The file also names the workspace the session last ran in, so that
//! `dogear adopt` (`adopt.rs`) finds what an ended session left there and
//! a person at a shell sees every session's dogears (`workspace.rs`), the
//! agent whose session it is, and the pane it ran in, under Rex, tmux or
//! Zellij, for `dogear status` to find it by.
//!
//! With no session id, a person in a shell or an agent that gives none,
//! the ledger is the terminal's label itself inside Herdr, and a local
//! file for the workspace outside it, beside the `sessions` folder.

use crate::ledger::{self, Entry};
use serde_json::{Value, json};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, SystemTime};

/// The label a Herdr terminal keeps its ledger on.
pub const LABEL: &str = "herdr.dogear";

/// The label beside it that says whose ledger that is: the session that
/// last mirrored its own there, and the dogears as it left them, as
/// `{"session":"<id>","dogears":[...]}`. Only a session writes it, so
/// where the label differs from it, someone else added or dismissed.
pub const MIRROR: &str = "herdr.dogear.mirror";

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
/// session's file calls that terminal: `rex:<id>`, `tmux:<id>`,
/// `zellij:<id>`.
pub const PANE_VARS: [(&str, &str); 3] = [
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
    /// An agent session's file, mirrored to the label of the Herdr
    /// terminal the session runs in, when it runs in one. `origin` is the
    /// session it was moved from, for a Claude Code background job,
    /// whose dogears it takes on. `workspace` is the one it runs in,
    /// kept in the file for `dogear adopt` to find it by, as are the
    /// `agent` whose session it is and the `pane` it runs in, where known.
    Session {
        id: String,
        file: PathBuf,
        terminal: Option<String>,
        workspace: Option<String>,
        origin: Option<String>,
        agent: Option<String>,
        pane: Option<String>,
    },
    /// A Herdr terminal's `herdr.dogear` label, by the terminal's address.
    Herdr { terminal: String },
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

/// The terminal `HC_TERMINAL_ID` names, when set and not blank.
pub fn terminal_from_env() -> Option<String> {
    std::env::var("HC_TERMINAL_ID").ok().and_then(stated)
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

fn hc_bin() -> String {
    std::env::var("HC_BIN")
        .ok()
        .filter(|bin| !bin.is_empty())
        .unwrap_or_else(|| "hc".into())
}

/// Runs Herdr's `hc`, or what `HC_BIN` names in its place.
pub(crate) fn hc(args: &[&str]) -> Result<Output, Error> {
    let bin = hc_bin();
    Command::new(&bin)
        .args(args)
        .output()
        .map_err(|e| Error::new(format!("dogear: failed to run {bin}: {e}")))
}

/// `hc`'s own error where it gave one, else `fallback`, with its exit
/// code.
fn hc_failed(out: &Output, fallback: String) -> Error {
    let stderr = String::from_utf8_lossy(&out.stderr).trim_end().to_string();
    Error {
        message: if stderr.is_empty() { fallback } else { stderr },
        code: out.status.code().filter(|code| *code != 0).unwrap_or(1),
    }
}

/// A terminal's label, and the mirror beside it: the session that last
/// mirrored its ledger there, if any, and the dogears as it left them.
/// `live` is whether the terminal still runs.
#[derive(Debug, Default)]
pub(crate) struct Label {
    pub(crate) dogears: Vec<Entry>,
    pub(crate) session: Option<String>,
    pub(crate) mirrored: Vec<Entry>,
    pub(crate) live: bool,
}

/// `terminal`'s label and its mirror.
pub(crate) fn read_label(terminal: &str) -> Result<Label, Error> {
    let out = hc(&["get", "--json", terminal])?;
    if !out.status.success() {
        return Err(hc_failed(
            &out,
            format!("dogear: failed to read terminal {terminal}"),
        ));
    }
    let data: Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| Error::new(format!("dogear: invalid JSON from hc get: {e}")))?;
    let label = |name| data["labels"][name].as_str().unwrap_or_default();
    let mirror: Value = serde_json::from_str(label(MIRROR)).unwrap_or_default();
    Ok(Label {
        dogears: ledger::parse(label(LABEL)),
        session: mirror["session"].as_str().map(String::from),
        mirrored: ledger::from_value(&mirror["dogears"]),
        live: data["state"].as_str() == Some("live"),
    })
}

/// Replaces the entries on `terminal`'s label. None removes the label.
/// For `session`, the mirror beside it is replaced too; else it is left
/// as it is, so the entries read as changed by someone else.
fn write_label(terminal: &str, entries: &[Entry], session: Option<&str>) -> Result<(), Error> {
    let mirror = session.map(|id| match entries {
        [] => String::new(),
        _ => json!({ "session": id, "dogears": entries }).to_string(),
    });
    set_label(terminal, entries, mirror.as_deref())
}

/// Sets `terminal`'s label to `entries`, none removing it, and, when
/// given, the mirror beside it to `mirror`, a blank one removing it.
pub(crate) fn set_label(
    terminal: &str,
    entries: &[Entry],
    mirror: Option<&str>,
) -> Result<(), Error> {
    let mut label = format!("{LABEL}=");
    if !entries.is_empty() {
        label += &ledger::serialize(entries);
    }
    let mirror = mirror.map(|mirror| format!("{MIRROR}={mirror}"));
    let mut args = vec!["label", terminal, &label];
    args.extend(mirror.as_deref());
    let out = hc(&args)?;
    if !out.status.success() {
        return Err(hc_failed(
            &out,
            format!("dogear: failed to update terminal {terminal}"),
        ));
    }
    Ok(())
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

/// What a session's file holds: the session's id, its dogears, the terminal
/// they were last mirrored to, the workspace the session last ran in,
/// which files from before `dogear adopt` lack, the session whose dogears it
/// took on as a background job, if it did, and, where known, the agent
/// whose session it is and the pane it last ran in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Saved {
    pub(crate) session: Option<String>,
    pub(crate) dogears: Vec<Entry>,
    pub(crate) terminal: Option<String>,
    pub(crate) workspace: Option<String>,
    adopted: Option<String>,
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
            terminal: text("terminal"),
            workspace: text("workspace"),
            adopted: text("adopted"),
            agent: text("agent"),
            pane: text("pane"),
        })
    }

    /// The dogears as the session `id`, whose file this is, would read them
    /// now: with what was dismissed on `label`, that of the terminal it
    /// last mirrored to, gone, and what was handed to it there. If the
    /// label couldn't be read, or went to another session, the file
    /// stands.
    pub(crate) fn as_shown(&self, id: &str, label: Option<&Label>) -> Vec<Entry> {
        match label.filter(|label| label.session.as_deref() == Some(id)) {
            Some(label) => ledger::merge(&self.dogears, &label.mirrored, &label.dogears),
            None => self.dogears.clone(),
        }
    }

    /// Writes the file, and removes the files of sessions long unused.
    /// With no dogears, no file is left behind, unless it has to say whose
    /// it took on.
    fn write(&self, file: &Path) -> Result<(), Error> {
        if self.dogears.is_empty() && self.adopted.is_none() {
            return remove(file);
        }
        let mut data = json!({ "session": self.session, "dogears": self.dogears });
        if let Some(terminal) = &self.terminal {
            data["terminal"] = json!(terminal);
        }
        if let Some(workspace) = &self.workspace {
            data["workspace"] = json!(workspace);
        }
        for (name, value) in [
            ("adopted", &self.adopted),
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

    /// The session `id` now runs in `terminal`: clears the label it left
    /// on another, if that is still its own and as it left it. A terminal
    /// that is gone, or whose label changed or went to another session
    /// since, is left alone.
    fn leave_for(&self, terminal: &str, id: &str) {
        let Some(old) = self.terminal.as_deref().filter(|old| *old != terminal) else {
            return;
        };
        let untouched =
            |label: Label| label.session.as_deref() == Some(id) && label.dogears == label.mirrored;
        if read_label(old).is_ok_and(untouched) {
            let _ = write_label(old, &[], Some(id));
        }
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

    /// The session's ledger, to read or change from outside the session:
    /// mirrored to the terminal whose label still shows it as this
    /// session's, and to none otherwise. What the file says of where the
    /// session runs stays as it is, also when closing the last dogear
    /// removes the file and `Store::reopen` brings it back.
    pub(crate) fn store(&self) -> Store {
        let shown = |terminal: &&str| {
            read_label(terminal).is_ok_and(|label| label.session.as_ref() == Some(&self.id))
        };
        Store::Session {
            id: self.id.clone(),
            file: self.file.clone(),
            terminal: self
                .saved
                .terminal
                .as_deref()
                .filter(shown)
                .map(String::from),
            workspace: self.saved.workspace.clone(),
            origin: None,
            agent: self.saved.agent.clone(),
            pane: self.saved.pane.clone(),
        }
    }

    /// The dogears as the session would read them now, as `Saved::as_shown`
    /// has it.
    pub(crate) fn shown(&self) -> Vec<Entry> {
        let label = self.saved.terminal.as_deref().map(read_label);
        self.saved
            .as_shown(&self.id, label.and_then(Result::ok).as_ref())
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
    /// The ledger of `session` in `terminal`, either of which there may
    /// be none of: the session's own file, else the terminal's label,
    /// else the file of the workspace the current directory is in.
    pub fn open(session: Option<String>, terminal: Option<String>) -> Result<Store, Error> {
        match (session.and_then(stated), terminal.and_then(stated)) {
            (Some(id), terminal) => {
                let state = state_dir().ok_or_else(|| {
                    Error::new("dogear: no home directory to keep this session's dogears in")
                })?;
                let file = state.join("sessions").join(format!("{}.json", safe(&id)));
                Ok(Store::Session {
                    id,
                    file,
                    terminal,
                    workspace: current_workspace(),
                    origin: None,
                    agent: None,
                    pane: pane_from_env(),
                })
            }
            (None, Some(terminal)) => Ok(Store::Herdr { terminal }),
            (None, None) => {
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

    /// This ledger, as that of a session moved from the session `origin`,
    /// a Claude Code background job from the one it carries on. Any
    /// other ledger has no part in that.
    pub fn moved_from(mut self, from: Option<String>) -> Store {
        if let Store::Session { id, origin, .. } = &mut self {
            *origin = from.and_then(stated).filter(|from| from != id);
        }
        self
    }

    /// This ledger, as that of a session of `agent`. Any other ledger
    /// has no agent.
    pub fn by(mut self, name: Option<String>) -> Store {
        if let Store::Session { agent, .. } = &mut self {
            *agent = name.and_then(stated);
        }
        self
    }

    /// Whether `now` is the same session's ledger, in another terminal
    /// or in none.
    pub fn moved_to(&self, now: &Store) -> bool {
        match (self, now) {
            (
                Store::Session { id, terminal, .. },
                Store::Session {
                    id: same,
                    terminal: next,
                    ..
                },
            ) => id == same && terminal != next,
            _ => false,
        }
    }

    /// The entries as they are now.
    pub fn load(&self) -> Result<Vec<Entry>, Error> {
        match self {
            Store::Session {
                id,
                file,
                terminal,
                workspace,
                origin,
                agent,
                pane,
            } => {
                let saved = Saved::read(file)?;
                let label = terminal.as_deref().map(read_label).transpose()?;
                // A session moved from another takes on that one's dogears,
                // once, as that one would read them now, by the label in
                // the terminal the other last mirrored to, wherever this
                // session is. They move, so the other keeps none, and
                // its file goes.
                let origin = origin
                    .as_ref()
                    .filter(|origin| saved.adopted.as_ref() != Some(*origin))
                    .map(|origin| {
                        (
                            origin,
                            file.with_file_name(format!("{}.json", safe(origin))),
                        )
                    });
                let mut ours = saved.dogears.clone();
                if let Some((origin, theirs)) = &origin {
                    let theirs = Saved::read(theirs)?;
                    let label = theirs
                        .terminal
                        .as_deref()
                        .and_then(|terminal| read_label(terminal).ok());
                    ours = ledger::merge(&ours, &[], &theirs.as_shown(origin, label.as_ref()));
                }
                let adopted = origin
                    .as_ref()
                    .map(|(origin, _)| (*origin).clone())
                    .or_else(|| saved.adopted.clone());
                // What changed on the label since this session mirrored
                // to it applies, and so does what changed since the
                // session it took its dogears from did: it may come to that
                // one's terminal only after taking them on. Under any
                // other session's mirror, what that one left is its own
                // and stays out of this ledger: only what was added
                // since, a hand-off, joins. With no mirror, that is all
                // of it.
                let dogears = match &label {
                    None => ours,
                    Some(label)
                        if label.session.as_deref() == Some(id)
                            || (label.session.is_some() && label.session == adopted) =>
                    {
                        ledger::merge(&ours, &label.mirrored, &label.dogears)
                    }
                    Some(label) => {
                        let handed = ledger::merge(&[], &label.mirrored, &label.dogears);
                        ledger::merge(&ours, &[], &handed)
                    }
                };
                if let (Some(terminal), Some(label)) = (terminal, &label) {
                    let session = (!dogears.is_empty()).then_some(id.as_str());
                    if label.dogears != dogears
                        || label.mirrored != dogears
                        || label.session.as_deref() != session
                    {
                        write_label(terminal, &dogears, Some(id))?;
                    }
                    saved.leave_for(terminal, id);
                }
                let now = Saved {
                    session: Some(id.clone()),
                    dogears,
                    terminal: terminal.clone().or_else(|| saved.terminal.clone()),
                    workspace: workspace.clone().or_else(|| saved.workspace.clone()),
                    adopted,
                    agent: agent.clone().or_else(|| saved.agent.clone()),
                    pane: pane.clone().or_else(|| saved.pane.clone()),
                };
                if now == saved {
                    touch(file);
                } else {
                    now.write(file)?;
                }
                if let Some((_, theirs)) = &origin {
                    remove(theirs)?;
                }
                Ok(now.dogears)
            }
            Store::Herdr { terminal } => Ok(read_label(terminal)?.dogears),
            Store::Workspace { file, .. } => Ok(ledger::from_value(&read_json(file)?["dogears"])),
        }
    }

    /// The session's agent has gone from its terminal: takes the session's
    /// dogears off the label there, while the file keeps them for when it
    /// is resumed. A label that went to another session since is left
    /// alone. Where the label changed since the session last wrote it,
    /// what was dismissed leaves the file too, and what was added, a
    /// hand-off, stays on the label, with no mirror, for the next
    /// session there to adopt. Any other ledger stays as it is.
    pub fn leave(&self) -> Result<(), Error> {
        let Store::Session {
            id,
            file,
            terminal: Some(terminal),
            ..
        } = self
        else {
            return Ok(());
        };
        let label = read_label(terminal)?;
        if label.session.as_deref() != Some(id) {
            return Ok(());
        }
        let handed = ledger::merge(&[], &label.mirrored, &label.dogears);
        if label.dogears != label.mirrored {
            let saved = Saved::read(file)?;
            // The label less the hand-off is what is left of the
            // session's own.
            let kept = ledger::merge(&label.dogears, &handed, &[]);
            let now = Saved {
                session: Some(id.clone()),
                dogears: ledger::merge(&saved.dogears, &label.mirrored, &kept),
                ..saved.clone()
            };
            if now != saved {
                now.write(file)?;
            }
        }
        set_label(terminal, &handed, Some(""))
    }

    /// Closes every entry, those the session had yet to take on from the
    /// one it was moved from included: read first, they are taken on, so
    /// none comes back at the next read.
    pub fn clear(&self) -> Result<(), Error> {
        self.load()?;
        self.save(&[])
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
    /// place `at`, unless its text is open again. A session's label takes
    /// it too, but not one that went to another session since.
    pub(crate) fn reopen(&self, entry: &Entry, at: usize) -> Result<(), Error> {
        let mut store = self.clone();
        if let Store::Session { id, terminal, .. } = &mut store {
            *terminal = terminal.take().filter(|terminal| {
                read_label(terminal).is_ok_and(|label| match &label.session {
                    Some(session) => session == id,
                    None => label.dogears.is_empty(),
                })
            });
        }
        let mut entries = store.load()?;
        let text = ledger::fold(&entry.t);
        if entries.iter().all(|open| ledger::fold(&open.t) != text) {
            entries.insert(at.min(entries.len()), entry.clone());
            store.save(&entries)?;
        }
        Ok(())
    }

    /// Replaces the entries with `entries`. None leaves no label, and no
    /// file where there is nothing else to remember.
    pub fn save(&self, entries: &[Entry]) -> Result<(), Error> {
        match self {
            Store::Session {
                id,
                file,
                terminal,
                workspace,
                agent,
                pane,
                ..
            } => {
                let saved = Saved::read(file)?;
                if let Some(terminal) = terminal {
                    write_label(terminal, entries, Some(id))?;
                    saved.leave_for(terminal, id);
                }
                let now = Saved {
                    session: Some(id.clone()),
                    dogears: entries.to_vec(),
                    terminal: terminal.clone().or(saved.terminal),
                    workspace: workspace.clone().or(saved.workspace),
                    adopted: saved.adopted,
                    agent: agent.clone().or(saved.agent),
                    pane: pane.clone().or(saved.pane),
                };
                now.write(file)
            }
            Store::Herdr { terminal } => write_label(terminal, entries, None),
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
