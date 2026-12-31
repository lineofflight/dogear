//! `dogear adopt`: what sessions that ended with dogears open left in this
//! workspace, for the one that follows to take on or drop. A session
//! starts empty, and an ended one's file waits for it to be resumed; when
//! it never will be, after a crash, a reboot or a change of agent, this
//! brings its dogears back. Only on request: a worker, or a session meant
//! to start afresh, sees none of them.

use crate::ledger::{self, Entry};
use crate::store::{self, Error, Kept, Store};
use std::cmp::Reverse;
use std::path::PathBuf;
use std::time::SystemTime;

/// An ended session's dogears.
#[derive(Debug)]
pub struct Orphan {
    /// The session's id.
    pub id: String,
    /// The agent whose session it was, where its file says.
    pub agent: Option<String>,
    /// When the session last used its file.
    pub used: SystemTime,
    pub dogears: Vec<Entry>,
    file: PathBuf,
}

/// The orphans `store`'s workspace has, the last used first: every other
/// session that last ran there and has dogears open. Nothing tells a
/// running session from an ended one, so one still at work counts too.
pub fn find(store: &Store) -> Vec<Orphan> {
    let workspace = match store {
        Store::Session { workspace, .. } => workspace.clone(),
        Store::Workspace { root, .. } => Some(root.to_string_lossy().into_owned()),
    };
    let mut own = vec![store::session_from_env()];
    if let Store::Session { id, .. } = store {
        own.push(Some(id.clone()));
    }

    let mut orphans: Vec<Orphan> = store::sessions()
        .into_iter()
        .filter_map(|kept| {
            let Kept {
                id,
                file,
                used,
                saved,
            } = kept;
            let here = workspace.is_some() && saved.workspace == workspace;
            if !here || saved.dogears.is_empty() || own.contains(&Some(id.clone())) {
                return None;
            }
            Some(Orphan {
                id,
                agent: saved.agent,
                used,
                dogears: saved.dogears,
                file,
            })
        })
        .collect();
    orphans.sort_by(|a, b| (Reverse(a.used), &a.id).cmp(&(Reverse(b.used), &b.id)));
    orphans
}

/// The one of `orphans` whose id starts with `prefix`, or is it.
pub fn pick(orphans: Vec<Orphan>, prefix: &str) -> Result<Orphan, Error> {
    let mut found: Vec<Orphan> = orphans
        .into_iter()
        .filter(|orphan| orphan.id.starts_with(prefix))
        .collect();
    if let Some(whole) = found.iter().position(|orphan| orphan.id == prefix) {
        return Ok(found.swap_remove(whole));
    }
    match found.len() {
        0 => Err(Error::new(format!(
            "dogear: no orphaned session starts with {prefix:?}"
        ))),
        1 => Ok(found.remove(0)),
        n => {
            let ids: Vec<_> = found
                .iter()
                .map(|orphan| ledger::printable(&orphan.id))
                .collect();
            Err(Error::new(format!(
                "dogear: {prefix:?} matches {n} orphaned sessions: {}",
                ids.join(", ")
            )))
        }
    }
}

/// Moves the dogears of `orphans` to `store`, the last used session's last,
/// and returns what it then holds. Their files go once that is saved.
pub fn take(store: &Store, mut orphans: Vec<Orphan>) -> Result<Vec<Entry>, Error> {
    orphans.sort_by(|a, b| (a.used, &a.id).cmp(&(b.used, &b.id)));
    let mut entries = store.load()?;
    for orphan in &orphans {
        entries = ledger::merge(&entries, &[], &orphan.dogears);
    }
    store.save(&entries)?;
    for orphan in &orphans {
        orphan.drop()?;
    }
    Ok(entries)
}

impl Orphan {
    /// Deletes the session's file.
    pub fn drop(&self) -> Result<(), Error> {
        store::remove(&self.file)
    }
}
