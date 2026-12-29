//! `dogear adopt`: what sessions that ended with loops open left in this
//! workspace, for the one that follows to take on or drop. A session
//! starts empty, and an ended one's file waits for it to be resumed; when
//! it never will be, after a crash, a reboot or a change of agent, this
//! brings its loops back. Only on request: a worker, or a session meant
//! to start afresh, sees none of them.

use crate::ledger::{self, Entry};
use crate::store::{self, Error, Label, Saved, Store};
use std::cmp::Reverse;
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

/// An ended session's open loops.
#[derive(Debug)]
pub struct Orphan {
    /// The session's id.
    pub id: String,
    /// When the session last used its file.
    pub used: SystemTime,
    /// Its loops, less those dismissed on its terminal's label since.
    pub loops: Vec<Entry>,
    file: PathBuf,
    /// The terminal whose label still shows them as this session's.
    shown_in: Option<String>,
}

/// The orphans `store`'s workspace has: those of its own terminal first,
/// then the last used first.
///
/// A file from before files named their workspace counts by its terminal,
/// when that is this one. A session whose loops another live terminal
/// shows as its own is still at work there. Outside Herdr nothing tells a
/// running session from an ended one, so it counts too.
pub fn find(store: &Store) -> Vec<Orphan> {
    let (terminal, workspace) = match store {
        Store::Session {
            terminal,
            workspace,
            ..
        } => (terminal.clone(), workspace.clone()),
        Store::Herdr { terminal } => (Some(terminal.clone()), store::current_workspace()),
        Store::Workspace { root, .. } => (None, Some(root.to_string_lossy().into_owned())),
    };
    // Its own, also when it named a terminal's ledger instead, and the one
    // a background job carries on, which `Store::load` takes on itself.
    let mut own = vec![store::session_from_env()];
    if let Store::Session { id, origin, .. } = store {
        own.extend([Some(id.clone()), origin.clone()]);
    }

    let files = store::state_dir().and_then(|dir| fs::read_dir(dir.join("sessions")).ok());
    let mut orphans: Vec<(bool, Orphan)> = files
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let file = entry.path();
            if file.extension()? != "json" {
                return None;
            }
            let used = entry.metadata().and_then(|meta| meta.modified()).ok()?;
            let saved = Saved::read(&file).ok()?;
            let id = saved
                .session
                .clone()
                .or_else(|| Some(file.file_stem()?.to_str()?.to_string()))?;
            if saved.loops.is_empty() || own.contains(&Some(id.clone())) {
                return None;
            }
            let here = terminal.is_some() && saved.terminal == terminal;
            let matches = match &saved.workspace {
                Some(_) => saved.workspace == workspace,
                None => here,
            };
            if !matches {
                return None;
            }
            let label = saved
                .terminal
                .as_deref()
                .and_then(|terminal| store::read_label(terminal).ok());
            let shows = |label: &Label| label.session.as_ref() == Some(&id);
            let shown = label.as_ref().is_some_and(shows);
            if shown && !here && label.as_ref().is_some_and(|label| label.live) {
                return None;
            }
            let loops = saved.as_shown(&id, label.as_ref());
            let orphan = Orphan {
                id,
                used,
                loops,
                file,
                shown_in: saved.terminal.filter(|_| shown),
            };
            (!orphan.loops.is_empty()).then_some((here, orphan))
        })
        .collect();
    orphans.sort_by(|(a_here, a), (b_here, b)| {
        (Reverse(a_here), Reverse(a.used), &a.id).cmp(&(Reverse(b_here), Reverse(b.used), &b.id))
    });
    orphans.into_iter().map(|(_, orphan)| orphan).collect()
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
            let ids: Vec<_> = found.iter().map(|orphan| orphan.id.as_str()).collect();
            Err(Error::new(format!(
                "dogear: {prefix:?} matches {n} orphaned sessions: {}",
                ids.join(", ")
            )))
        }
    }
}

/// Moves the loops of `orphans` to `store`, the last used session's last,
/// and returns what it then holds. Their files go once that is saved.
pub fn take(store: &Store, mut orphans: Vec<Orphan>) -> Result<Vec<Entry>, Error> {
    orphans.sort_by(|a, b| (a.used, &a.id).cmp(&(b.used, &b.id)));
    let mut entries = store.load()?;
    for orphan in &orphans {
        entries = ledger::merge(&entries, &[], &orphan.loops);
    }
    store.save(&entries)?;
    for orphan in &orphans {
        orphan.leave_label(store, &entries)?;
        orphan.drop()?;
    }
    Ok(entries)
}

impl Orphan {
    /// Deletes the session's file.
    pub fn drop(&self) -> Result<(), Error> {
        store::remove(&self.file)
    }

    /// The loops moved to `store`, which holds `entries`: a label that
    /// still shows them as this session's no longer does.
    fn leave_label(&self, store: &Store, entries: &[Entry]) -> Result<(), Error> {
        let Some(shown_in) = &self.shown_in else {
            return Ok(());
        };
        match store {
            // Saving has put the session's own mirror there.
            Store::Session {
                terminal: Some(terminal),
                ..
            } if terminal == shown_in => Ok(()),
            // The label is the ledger. Under the ended session's mirror
            // the next session there would leave its loops, and their
            // file is about to go, so they stay as a hand-off.
            Store::Herdr { terminal } if terminal == shown_in => {
                store::set_label(terminal, entries, Some(""))
            }
            // A terminal that ended, most likely gone by now.
            _ => {
                let _ = store::set_label(shown_in, &[], Some(""));
                Ok(())
            }
        }
    }
}
