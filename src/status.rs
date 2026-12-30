//! `dogear status`: how many dogears are open and how old the oldest is,
//! on one line, as `3 open · 2d`, for a status line, a prompt or a bar to
//! show. Nothing at all with none open. It only reads: no file is touched
//! and no label rewritten, however often it runs.
//!
//! Whose dogears, by the first of these that says: `--session`; the JSON an
//! agent's status line gives on stdin, as Claude Code's does, with the
//! session in `session_id`; the session id an agent gives its shell
//! commands; the session last seen in this pane, under Rex, tmux or
//! Zellij, or the label of this Herdr terminal; else every session in the
//! workspace.
//!
//! Each run leaves the time in `status-seen` in the state directory. To
//! `dogear mcp` that says the user has somewhere to see the count, so its
//! instructions don't ask the agent to mention it. An integration that
//! says so itself, with `DOGEAR_SURFACE`, speaks only for its own agent,
//! and leaves no time.

use crate::ledger::{self, Entry};
use crate::store::{self, Kept, Store};
use crate::workspace;
use serde_json::{Value, json};
use std::io::{IsTerminal, Read};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;
use std::{env, fs, thread};

/// The file in the state directory saying when `dogear status` last ran,
/// in Unix seconds.
pub const SEEN: &str = "status-seen";

/// How long a status line last seen still counts as there.
const WEEK: u64 = 7 * 24 * 60 * 60;

/// How often the time in `SEEN` is written again.
const HOUR: u64 = 60 * 60;

const DAY: u64 = 24 * 60 * 60;

/// The colors of Herdr's rings: a day old, and three.
const AMBER: u8 = 214;
const CORAL: u8 = 209;
const RESET: &str = "\x1b[0m";

/// How long a status line's JSON is waited for on a stdin that stays
/// open and silent.
const PIPED: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Color {
    Auto,
    Always,
    Never,
}

impl Color {
    fn parse(name: &str) -> Option<Color> {
        match name {
            "auto" => Some(Color::Auto),
            "always" => Some(Color::Always),
            "never" => Some(Color::Never),
            _ => None,
        }
    }
}

/// Whose dogears were counted.
struct Found {
    /// How they were found: `session`, `pane`, `terminal` or `workspace`.
    scope: &'static str,
    session: Option<String>,
    dogears: Vec<Entry>,
}

/// Whether `DOGEAR_SURFACE` says the agent shows the count itself.
pub fn declared() -> bool {
    env::var_os("DOGEAR_SURFACE").is_some_and(|surface| !surface.is_empty())
}

/// When `dogear status` last ran, in Unix seconds.
pub fn seen() -> Option<u64> {
    let file = store::state_dir()?.join(SEEN);
    fs::read_to_string(file).ok()?.trim().parse().ok()
}

/// Whether the user has somewhere to see their dogears besides the
/// agent's replies: Herdr, an integration that says so, or a status line
/// that ran in the last week.
pub fn ambient() -> bool {
    let recent = |seen: u64| ledger::now().saturating_sub(seen) < WEEK;
    store::terminal_from_env().is_some() || declared() || seen().is_some_and(recent)
}

/// Leaves the time in `SEEN`, unless it is there from the last hour.
fn mark_seen(now: u64) {
    if declared() || seen().is_some_and(|seen| now.saturating_sub(seen) < HOUR) {
        return;
    }
    if let Some(dir) = store::state_dir() {
        let _ =
            fs::create_dir_all(&dir).and_then(|()| fs::write(dir.join(SEEN), format!("{now}\n")));
    }
}

/// The JSON object on stdin, if there is one: read whole, but given up
/// on where stdin stays open and nothing comes.
fn piped() -> Option<Value> {
    if std::io::stdin().is_terminal() {
        return None;
    }
    let (send, got) = mpsc::channel();
    thread::spawn(move || {
        let mut text = String::new();
        let _ = std::io::stdin()
            .lock()
            .take(1 << 20)
            .read_to_string(&mut text);
        let _ = send.send(text);
    });
    let text = got.recv_timeout(PIPED).ok()?;
    serde_json::from_str::<Value>(&text)
        .ok()
        .filter(Value::is_object)
}

/// The session `id` names: the one with that id, else the only one whose
/// id starts so.
fn named(id: &str) -> Option<Kept> {
    if let Some(kept) = store::kept(id) {
        return Some(kept);
    }
    let mut found: Vec<Kept> = store::sessions()
        .into_iter()
        .filter(|kept| kept.id.starts_with(id))
        .collect();
    (found.len() == 1).then(|| found.remove(0))
}

/// The dogears of the session `id`, none where it keeps no file.
fn of_session(id: String, kept: Option<Kept>) -> Found {
    Found {
        scope: "session",
        dogears: kept.as_ref().map(Kept::shown).unwrap_or_default(),
        session: Some(kept.map_or(id, |kept| kept.id)),
    }
}

fn find(session: Option<String>, piped: Option<&Value>) -> Found {
    if let Some(id) = session {
        let kept = named(&id);
        return of_session(id, kept);
    }
    let text = |value: &Value| {
        value
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(String::from)
    };
    let given = piped.and_then(|piped| text(&piped["session_id"]));
    if let Some(id) = given.or_else(store::session_from_env) {
        let kept = store::kept(&id);
        return of_session(id, kept);
    }
    if let Some(pane) = store::pane_from_env()
        && let Some(kept) = store::sessions()
            .into_iter()
            .find(|kept| kept.saved.pane.as_ref() == Some(&pane))
    {
        return Found {
            scope: "pane",
            dogears: kept.shown(),
            session: Some(kept.id),
        };
    }
    if let Some(terminal) = store::terminal_from_env()
        && let Ok(label) = store::read_label(&terminal)
    {
        return Found {
            scope: "terminal",
            session: label.session,
            dogears: label.dogears,
        };
    }
    // The workspace the status line says it shows, else this one.
    let dir = piped
        .and_then(|piped| text(&piped["workspace"]["current_dir"]).or_else(|| text(&piped["cwd"])))
        .map(PathBuf::from)
        .or_else(|| env::current_dir().ok());
    let groups = dir
        .and_then(|dir| Store::workspace(&dir).ok())
        .and_then(|own| workspace::groups(&own).ok());
    Found {
        scope: "workspace",
        session: None,
        dogears: groups.as_deref().map(workspace::all).unwrap_or_default(),
    }
}

/// `3 open · 2d`: how many, and the age of the oldest whose age is known.
fn text(dogears: &[Entry], now: u64) -> String {
    let oldest = dogears.iter().filter_map(|entry| entry.at).min();
    match oldest {
        Some(at) => format!("{} open · {}", dogears.len(), ledger::age(at, now)),
        None => format!("{} open", dogears.len()),
    }
}

/// The color, of a terminal's 256, for dogears whose oldest is `age`
/// seconds old, if any.
pub(crate) fn color(age: u64) -> Option<u8> {
    match age {
        age if age >= 3 * DAY => Some(CORAL),
        age if age >= DAY => Some(AMBER),
        _ => None,
    }
}

/// `dogear status <args>`. None when `args` make no sense.
pub fn run(args: &[String]) -> Option<()> {
    let (mut as_json, mut session, mut colored) = (false, None, Color::Auto);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--json" {
            as_json = true;
        } else if arg == "--session" {
            session = Some(args.next()?.clone());
        } else if let Some(id) = arg.strip_prefix("--session=") {
            session = Some(id.to_string());
        } else if arg == "--color" {
            colored = Color::parse(args.next()?)?;
        } else {
            colored = Color::parse(arg.strip_prefix("--color=")?)?;
        }
    }
    let session = match session {
        Some(id) if id.trim().is_empty() => return None,
        Some(id) => Some(id.trim().to_string()),
        None => None,
    };

    let now = ledger::now();
    mark_seen(now);
    let piped = match session {
        Some(_) => None,
        None => piped(),
    };
    let found = find(session, piped.as_ref());
    let oldest = found.dogears.iter().filter_map(|entry| entry.at).min();
    let mut out = String::new();
    if as_json {
        let status = json!({
            "open": found.dogears.len(),
            "oldest": oldest,
            "age": oldest.map(|at| ledger::age(at, now)),
            "scope": found.scope,
            "session": found.session,
        });
        out = format!("{status}\n");
    } else if !found.dogears.is_empty() {
        // An agent's status line is no terminal, but shows colors.
        let shows = std::io::stdout().is_terminal() || piped.is_some();
        let plain = env::var_os("NO_COLOR").is_some_and(|no| !no.is_empty());
        let on = match colored {
            Color::Always => true,
            Color::Never => false,
            Color::Auto => shows && !plain,
        };
        let text = text(&found.dogears, now);
        let color = oldest
            .and_then(|at| color(now.saturating_sub(at)))
            .filter(|_| on);
        out = match color {
            Some(color) => format!("\x1b[38;5;{color}m{text}{RESET}\n"),
            None => format!("{text}\n"),
        };
    }
    crate::setup::print(&out);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_counts_and_ages_the_oldest() {
        let dogears = ledger::parse(r#"[{"t":"a","at":1000}, {"t":"b"}, {"t":"c","at":500}]"#);
        assert_eq!(text(&dogears, 500 + 2 * DAY), "3 open · 2d");
        assert_eq!(text(&ledger::parse(r#"["a"]"#), 9), "1 open");
    }

    #[test]
    fn a_day_is_amber_and_three_coral() {
        assert_eq!(color(DAY - 1), None);
        assert_eq!(color(DAY), Some(AMBER));
        assert_eq!(color(3 * DAY - 1), Some(AMBER));
        assert_eq!(color(3 * DAY), Some(CORAL));
    }
}
