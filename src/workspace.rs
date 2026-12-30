//! What a person at a shell sees. A command run as no agent session has
//! a ledger of its own, the terminal's label inside Herdr and the
//! workspace's file outside it, and reads beside it the loops of every
//! session in the workspace, each under its session: the agent, the
//! session's id cut short, when it was last active, and how to resume it.
//! `done` closes a loop in whichever of them has it, and `--session`
//! names one of them to work in.
//!
//! A session's loops are read as the session would read them now, what
//! was dismissed on its terminal's label since gone, without touching its
//! file, so looking never makes a session seem active.

use crate::ledger::{self, Entry};
use crate::store::{self, Error, Kept, Store};
use serde::Serialize;
use std::time::{SystemTime, UNIX_EPOCH};

/// Where a group's loops are kept.
enum Source {
    /// The command's own ledger.
    Own(Store),
    /// The workspace's file, where the command's own is a label.
    Workspace(Store),
    Session(Kept),
}

/// The loops of one ledger: the command's own, or a session's.
pub struct Group {
    source: Source,
    pub loops: Vec<Entry>,
}

impl Group {
    fn session(&self) -> Option<&Kept> {
        match &self.source {
            Source::Own(_) | Source::Workspace(_) => None,
            Source::Session(kept) => Some(kept),
        }
    }

    /// Closes `closed` where the group's loops are kept, a session's
    /// label with them where it still shows them.
    fn close(&self, closed: &[Entry]) -> Result<(), Error> {
        let store = match &self.source {
            Source::Own(store) | Source::Workspace(store) => store.clone(),
            Source::Session(kept) => kept.store(),
        };
        let entries = store.load()?;
        let left = ledger::merge(&entries, closed, &[]);
        if left != entries {
            store.save(&left)?;
        }
        Ok(())
    }
}

/// `own`, the command's ledger, first, then the workspace's file where
/// `own` is a label, then every session in its workspace that has loops
/// open, the last used first.
///
/// A session file from before files named their workspace counts by its
/// terminal, when that is `own`'s. Where `own` is a label that mirrors
/// one of the sessions, all of it is under that session, what was handed
/// over there since included, which the session takes on at its next
/// read.
pub fn groups(own: &Store) -> Result<Vec<Group>, Error> {
    let (terminal, workspace) = match own {
        Store::Herdr { terminal } => (Some(terminal.clone()), store::current_workspace()),
        Store::Workspace { root, .. } => (None, Some(root.to_string_lossy().into_owned())),
        Store::Session {
            terminal,
            workspace,
            ..
        } => (terminal.clone(), workspace.clone()),
    };
    let here = |kept: &Kept| match &kept.saved.workspace {
        Some(_) => kept.saved.workspace == workspace,
        None => terminal.is_some() && kept.saved.terminal == terminal,
    };
    let sessions: Vec<Group> = store::sessions()
        .into_iter()
        .filter(|kept| here(kept) && !matches!(own, Store::Session { id, .. } if *id == kept.id))
        .map(|kept| Group {
            loops: kept.shown(),
            source: Source::Session(kept),
        })
        .filter(|group| !group.loops.is_empty())
        .collect();

    let loops = match own {
        Store::Herdr { terminal } => {
            let label = store::read_label(terminal)?;
            let listed = |id: &String| {
                sessions
                    .iter()
                    .any(|group| group.session().unwrap().id == *id)
            };
            match label.session.as_ref().filter(|id| listed(id)) {
                Some(_) => Vec::new(),
                None => label.loops,
            }
        }
        _ => own.load()?,
    };
    let mut groups = vec![Group {
        source: Source::Own(own.clone()),
        loops,
    }];
    // Inside Herdr, what a person left in the workspace outside it.
    let file = match own {
        Store::Herdr { .. } => std::env::current_dir().ok(),
        _ => None,
    };
    if let Some(file) = file.and_then(|dir| Store::workspace(&dir).ok()) {
        groups.push(Group {
            loops: file.load()?,
            source: Source::Workspace(file),
        });
    }
    groups.extend(sessions);
    Ok(groups)
}

/// The one session `prefix` names: the session with that id, wherever it
/// ran, else the one in this workspace whose id starts so. Only a session
/// with a file can be found, one with loops open.
pub fn session(prefix: &str) -> Result<Store, Error> {
    let workspace = store::current_workspace();
    let mut found: Vec<Kept> = store::sessions()
        .into_iter()
        .filter(|kept| kept.id == prefix || kept.saved.workspace == workspace)
        .filter(|kept| kept.id.starts_with(prefix))
        .collect();
    if let Some(whole) = found.iter().position(|kept| kept.id == prefix) {
        return Ok(found.swap_remove(whole).store());
    }
    match found.len() {
        0 => Err(Error::new(format!(
            "dogear: no session with open loops here starts with {prefix:?}"
        ))),
        1 => Ok(found.remove(0).store()),
        n => {
            let ids: Vec<_> = found
                .iter()
                .map(|kept| ledger::printable(&kept.id))
                .collect();
            Err(Error::new(format!(
                "dogear: {prefix:?} matches {n} sessions: {}",
                ids.join(", ")
            )))
        }
    }
}

/// `then` in Unix seconds.
fn seconds(then: SystemTime) -> u64 {
    then.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// A session's id, cut short for a person to read and type.
pub fn short(id: &str) -> String {
    id.chars().take(8).collect()
}

/// How to resume the session `id` of `agent`, for the agents that say.
pub fn resume(agent: Option<&str>, id: &str) -> Option<String> {
    let command = match agent? {
        "claude-code" => "claude --resume",
        "codex" => "codex resume",
        "pi" => "pi --session",
        "antigravity" => "agy --conversation",
        _ => return None,
    };
    Some(format!("{command} {id}"))
}

/// A session on a line: its agent, where known, its id cut short, when it
/// was last active, and how to resume it, where known.
pub fn header(agent: Option<&str>, id: &str, used: SystemTime, now: u64) -> String {
    let active = match ledger::age(seconds(used), now).as_str() {
        "now" => "active now".to_string(),
        age => format!("active {age} ago"),
    };
    // Both were read from a file, and go to a terminal.
    let (agent, id) = (agent.map(ledger::printable), ledger::printable(id));
    let mut parts = vec![
        format!("{} {}", agent.as_deref().unwrap_or("session"), short(&id)),
        active,
    ];
    parts.extend(resume(agent.as_deref(), &id));
    parts.join(" · ")
}

/// The groups as a person reads them: the command's own loops numbered,
/// then the workspace's and each session's under a header. Nothing for
/// none.
pub fn render(groups: &[Group], now: u64) -> String {
    let mut text = String::new();
    for group in groups.iter().filter(|group| !group.loops.is_empty()) {
        let header = match &group.source {
            Source::Own(_) => {
                text += &ledger::numbered(&group.loops, now);
                continue;
            }
            Source::Workspace(_) => "workspace".to_string(),
            Source::Session(kept) => header(kept.saved.agent.as_deref(), &kept.id, kept.used, now),
        };
        if !text.is_empty() {
            text.push('\n');
        }
        text += &format!("{header}\n");
        for entry in &group.loops {
            text += &format!("  {}\n", ledger::line(entry, now));
        }
    }
    text
}

/// A loop as `list --json` prints it among a workspace's: the entry, and
/// for a session's, its session, agent and how to resume it.
#[derive(Serialize)]
struct Row<'a> {
    #[serde(flatten)]
    entry: &'a Entry,
    #[serde(skip_serializing_if = "Option::is_none")]
    session: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resume: Option<String>,
}

/// Every group's loops as one JSON array.
pub fn json(groups: &[Group]) -> String {
    let rows: Vec<Row> = groups
        .iter()
        .flat_map(|group| {
            let kept = group.session();
            let agent = kept.and_then(|kept| kept.saved.agent.as_deref());
            group.loops.iter().map(move |entry| Row {
                entry,
                session: kept.map(|kept| kept.id.as_str()),
                agent,
                resume: kept.and_then(|kept| resume(agent, &kept.id)),
            })
        })
        .collect();
    serde_json::to_string(&rows).expect("rows serialize")
}

/// Every loop open in `groups`.
pub fn all(groups: &[Group]) -> Vec<Entry> {
    groups
        .iter()
        .flat_map(|group| group.loops.iter().cloned())
        .collect()
}

/// What closing across a workspace had to refuse.
#[derive(Debug, Default)]
pub struct Refused {
    /// The tokens that matched no loop.
    pub missed: Vec<String>,
    /// The tokens that matched several, with a line for each of those.
    pub ambiguous: Vec<(String, Vec<String>)>,
}

/// Closes what `tokens` name, each in the ledger that has it, and takes
/// it out of `groups`. A number counts in the command's own ledger, the
/// first group, as `render` numbers it; an id or text is looked for in
/// every group, and closes nothing where it names more than one loop,
/// whether in one session or across several.
pub fn done(groups: &mut [Group], tokens: &[String], now: u64) -> Result<Refused, Error> {
    let all: Vec<(usize, usize)> = groups
        .iter()
        .enumerate()
        .flat_map(|(g, group)| (0..group.loops.len()).map(move |e| (g, e)))
        .collect();
    let mut closed = vec![false; all.len()];
    let mut refused = Refused::default();
    for token in tokens {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let found: Vec<usize> = if token.bytes().all(|b| b.is_ascii_digit()) {
            let index = token.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
            let own = groups.first().map_or(0, |group| group.loops.len());
            index.filter(|i| *i < own).into_iter().collect()
        } else {
            ledger::find(all.iter().map(|(g, e)| &groups[*g].loops[*e]), token)
        };
        match found[..] {
            [] => refused.missed.push(token.to_string()),
            [one] => closed[one] = true,
            _ => {
                let lines = found.iter().map(|i| {
                    let (g, e) = all[*i];
                    let line = ledger::line(&groups[g].loops[e], now);
                    match &groups[g].source {
                        Source::Own(_) => line,
                        Source::Workspace(_) => format!("{line}, in the workspace"),
                        Source::Session(kept) => {
                            let agent = kept.saved.agent.as_deref().unwrap_or("session");
                            let id = ledger::printable(&kept.id);
                            format!("{line}, in {} {}", ledger::printable(agent), short(&id))
                        }
                    }
                });
                refused.ambiguous.push((token.to_string(), lines.collect()));
            }
        }
    }
    for (g, group) in groups.iter_mut().enumerate() {
        let is_closed = |e: usize| {
            all.iter()
                .zip(&closed)
                .any(|(at, closed)| *closed && *at == (g, e))
        };
        let gone: Vec<Entry> = (0..group.loops.len())
            .filter(|e| is_closed(*e))
            .map(|e| group.loops[e].clone())
            .collect();
        if !gone.is_empty() {
            group.close(&gone)?;
            group.loops = ledger::merge(&group.loops, &gone, &[]);
        }
    }
    Ok(refused)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_header_names_the_agent_the_session_and_how_to_resume_it() {
        let used = UNIX_EPOCH + Duration::from_secs(1000);
        let id = "3f2a9c1b-0000-4000-8000-000000000001";
        assert_eq!(
            header(Some("claude-code"), id, used, 1000 + 18 * 60),
            format!("claude-code 3f2a9c1b · active 18m ago · claude --resume {id}")
        );
        assert_eq!(
            header(Some("codex"), id, used, 1000),
            format!("codex 3f2a9c1b · active now · codex resume {id}")
        );
        assert_eq!(resume(Some("pi"), id), Some(format!("pi --session {id}")));
        assert_eq!(
            resume(Some("antigravity"), id),
            Some(format!("agy --conversation {id}"))
        );
        // An agent that never said, or one unknown, has no way named.
        assert_eq!(
            header(None, "s1", used, 1000 + 86400 * 2),
            "session s1 · active 2d ago"
        );
        assert_eq!(resume(Some("other"), id), None);
    }
}
