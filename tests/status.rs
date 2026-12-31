//! `dogear status`: the count and the oldest dogear's age on a line, for
//! whichever session the line is about.

mod common;

use common::Env;
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DAY: u64 = 24 * 60 * 60;

const CC: &str = "3f2a9c1b-0000-4000-8000-000000000001";
const CX: &str = "0199aaaa-1111-7000-8000-000000000002";

const AMBER: &str = "\x1b[38;5;214m";
const CORAL: &str = "\x1b[38;5;209m";
const RESET: &str = "\x1b[0m";

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Writes the file of the session `id`, of the workspace, with a dogear
/// added each of `ages` seconds ago, and what else `more` says of it.
fn save(env: &Env, id: &str, ages: &[u64], more: Value) {
    let now = now();
    let dogears: Vec<Value> = ages
        .iter()
        .enumerate()
        .map(|(n, age)| json!({ "t": format!("{id} dogear {n}"), "at": now - age }))
        .collect();
    let mut file = json!({
        "session": id,
        "workspace": env.work().canonicalize().unwrap(),
        "dogears": dogears,
    });
    for (name, value) in more.as_object().unwrap() {
        file[name] = value.clone();
    }
    let path = env.session_path(id);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, file.to_string()).unwrap();
}

/// Claude Code's session with two dogears, the older two days old, and
/// Codex's with one from an hour ago.
fn sessions() -> Env {
    let env = Env::new();
    save(&env, CC, &[600, 2 * DAY + 60], json!({}));
    save(&env, CX, &[3600], json!({}));
    env
}

/// What `dogear status <args>` prints, run by `command`, given `stdin`.
fn status(mut command: Command, args: &[&str], stdin: Option<&str>) -> String {
    command
        .arg("status")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command.stdin(match stdin {
        Some(_) => Stdio::piped(),
        None => Stdio::null(),
    });
    let mut child = command.spawn().unwrap();
    if let Some(text) = stdin {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "dogear status {args:?}");
    assert!(out.stderr.is_empty(), "dogear status {args:?}");
    stdout(&out)
}

/// The same as a person in the workspace runs it.
fn plain_status(env: &Env, args: &[&str]) -> String {
    status(env.command(&env.work()), args, None)
}

fn json_status(env: &Env, args: &[&str]) -> Value {
    serde_json::from_str(&plain_status(env, &[args, &["--json"]].concat())).unwrap()
}

#[test]
fn nothing_open_prints_nothing_but_json() {
    let env = Env::new();
    assert_eq!(plain_status(&env, &[]), "");
    assert_eq!(plain_status(&env, &["--color=always"]), "");
    assert_eq!(
        json_status(&env, &[]),
        json!({ "open": 0, "oldest": null, "age": null, "scope": "workspace", "session": null })
    );
    assert_eq!(
        json_status(&env, &["--session", "none-1"]),
        json!({ "open": 0, "oldest": null, "age": null, "scope": "session", "session": "none-1" })
    );
}

#[test]
fn outside_any_session_it_counts_the_workspace_s() {
    let env = sessions();
    env.ok(&["add", "Mine"]);
    assert_eq!(plain_status(&env, &[]), "4 open · 2d\n");
    let status = json_status(&env, &[]);
    assert_eq!(status["open"], 4);
    assert_eq!(status["age"], "2d");
    assert_eq!(status["scope"], "workspace");
    assert_eq!(status["session"], Value::Null);
    let oldest = status["oldest"].as_u64().unwrap();
    assert!((2 * DAY + 60..2 * DAY + 120).contains(&(now() - oldest)));
    // Another workspace has none of them.
    let other = env.dir.path().join("other");
    fs::create_dir_all(&other).unwrap();
    assert_eq!(status_in(&env, &other), "");
    // A dogear of no known age counts, and gives none.
    let env = Env::new();
    fs::create_dir_all(env.state_dir()).unwrap();
    env.ok(&["add", "Mine"]);
    let ledger = &env.ledgers()[0];
    let file = json!({ "workspace": env.work().canonicalize().unwrap(), "dogears": ["Old one"] });
    fs::write(ledger, file.to_string()).unwrap();
    assert_eq!(plain_status(&env, &[]), "1 open\n");
}

fn status_in(env: &Env, dir: &std::path::Path) -> String {
    status(env.command(dir), &[], None)
}

#[test]
fn a_session_named_is_the_one_counted() {
    let env = sessions();
    assert_eq!(plain_status(&env, &["--session", CX]), "1 open · 1h\n");
    assert_eq!(
        plain_status(&env, &[&format!("--session={CC}")]),
        "2 open · 2d\n"
    );
    // By the start of its id too, and before the command as for the rest.
    assert_eq!(plain_status(&env, &["--session", "0199"]), "1 open · 1h\n");
    let before = status(
        {
            let mut command = env.command(&env.work());
            command.args(["--session", "3f2a"]);
            command
        },
        &[],
        None,
    );
    assert_eq!(before, "2 open · 2d\n");
    assert_eq!(json_status(&env, &["--session", "0199"])["session"], CX);
    // One that keeps no file has none open.
    assert_eq!(plain_status(&env, &["--session", "nope"]), "");
}

#[test]
fn claude_code_s_status_line_names_the_session_on_stdin() {
    let env = sessions();
    let line = |input: &Value| {
        let command = env.command(&env.dir.path().join("home"));
        status(command, &[], Some(&input.to_string()))
    };
    // As Claude Code gives it: the session, and where it works.
    let input = json!({
        "hook_event_name": "Status",
        "session_id": CX,
        "cwd": env.work(),
        "workspace": { "current_dir": env.work(), "project_dir": env.work() },
        "model": { "id": "claude", "display_name": "Claude" },
    });
    assert_eq!(line(&input), "1 open · 1h\n");
    // Colored, as its status line shows colors though it is no terminal.
    let old = json!({ "session_id": CC });
    assert_eq!(line(&old), format!("{AMBER}2 open · 2d{RESET}\n"));
    // A session with nothing open shows nothing, whatever others have.
    assert_eq!(
        line(&json!({ "session_id": "fresh-1", "cwd": env.work() })),
        ""
    );
    // The session on stdin wins over the one in the environment.
    let mut command = env.command(&env.work());
    command.env("CLAUDE_CODE_SESSION_ID", CC);
    assert_eq!(
        status(command, &[], Some(&input.to_string())),
        "1 open · 1h\n"
    );
    // With no session named, the workspace it names, else this one.
    let dir = json!({ "workspace": { "current_dir": env.work() }, "cwd": "/nowhere" });
    assert_eq!(line(&dir), format!("{AMBER}3 open · 2d{RESET}\n"));
    assert_eq!(
        line(&json!({ "cwd": env.work().join("sub") })),
        format!("{AMBER}3 open · 2d{RESET}\n")
    );
    assert_eq!(line(&json!({})), "");
    // What is no JSON object is no status line's.
    for input in ["", "not json", "[1]", "3"] {
        let command = env.command(&env.work());
        assert_eq!(
            status(command, &[], Some(input)),
            "3 open · 2d\n",
            "{input:?}"
        );
    }
}

#[test]
fn an_agent_s_shell_counts_its_session_s() {
    let env = sessions();
    for (var, id, line) in [
        ("CLAUDE_CODE_SESSION_ID", CC, "2 open · 2d\n"),
        ("CODEX_THREAD_ID", CX, "1 open · 1h\n"),
        ("PI_SESSION_ID", "fresh-1", ""),
    ] {
        let mut command = env.command(&env.work());
        command.env(var, id);
        assert_eq!(status(command, &[], None), line, "{var}");
    }
}

#[test]
fn a_pane_shows_the_session_last_seen_in_it() {
    let env = sessions();
    save(&env, "tmux-1", &[60], json!({ "pane": "tmux:%3" }));
    save(&env, "zellij-1", &[60, 120], json!({ "pane": "zellij:4" }));
    save(
        &env,
        "rex-1",
        &[60, 120, 4 * DAY],
        json!({ "pane": "rex:b7" }),
    );
    save(&env, "herdr-1", &[60, 3600], json!({ "pane": "herdr:t8k" }));
    let pane = |vars: &[(&str, &str)], args: &[&str]| {
        // Wherever the bar that asks runs.
        let mut command = env.command(&env.dir.path().join("home"));
        command.envs(vars.iter().copied());
        status(command, args, None)
    };
    assert_eq!(pane(&[("TMUX_PANE", "%3")], &[]), "1 open · 1m\n");
    assert_eq!(pane(&[("ZELLIJ_PANE_ID", "4")], &[]), "2 open · 2m\n");
    assert_eq!(pane(&[("REX_BLOCK", "b7")], &[]), "3 open · 4d\n");
    assert_eq!(pane(&[("HC_TERMINAL_ID", "t8k")], &[]), "2 open · 1h\n");
    let found: Value = serde_json::from_str(&pane(&[("TMUX_PANE", "%3")], &["--json"])).unwrap();
    assert_eq!(found["scope"], "pane");
    assert_eq!(found["session"], "tmux-1");
    // The session last used there, of several that were.
    save(&env, "tmux-0", &[60, 60, 60], json!({ "pane": "tmux:%3" }));
    let old = SystemTime::now() - Duration::from_secs(3600);
    let file = fs::File::options()
        .append(true)
        .open(env.session_path("tmux-0"))
        .unwrap();
    file.set_modified(old).unwrap();
    assert_eq!(pane(&[("TMUX_PANE", "%3")], &[]), "1 open · 1m\n");
    // A pane no session was seen in shows its workspace's, here none.
    assert_eq!(pane(&[("TMUX_PANE", "%9")], &[]), "");
    // A session named any other way comes first.
    assert_eq!(
        pane(&[("TMUX_PANE", "%3"), ("CODEX_THREAD_ID", CX)], &[]),
        "1 open · 1h\n"
    );
}

#[test]
fn a_session_s_file_names_the_pane_its_shell_runs_in() {
    let env = Env::new();
    let run = |pane: &str, id: &str| {
        let out = env
            .command(&env.work())
            .env("TMUX_PANE", pane)
            .env("CLAUDE_CODE_SESSION_ID", id)
            .args(["add", "Mine"])
            .output()
            .unwrap();
        assert!(out.status.success());
    };
    run("%3", CC);
    assert_eq!(env.session_file(CC).unwrap()["pane"], "tmux:%3");
    let mut command = env.command(&env.work());
    command.env("TMUX_PANE", "%3");
    assert_eq!(status(command, &[], None), "1 open · now\n");
    // Resumed in another pane, it is found there.
    run("%5", CC);
    assert_eq!(env.session_file(CC).unwrap()["pane"], "tmux:%5");
}

#[test]
fn inside_herdr_a_terminal_is_a_pane_as_any_other() {
    let env = sessions();
    let herdr = |terminal: &str, session: Option<&str>, args: &[&str]| {
        let mut command = env.command(&env.work());
        command.env("HC_TERMINAL_ID", terminal);
        command.envs(session.map(|id| ("CLAUDE_CODE_SESSION_ID", id)));
        command.args(args).output().map(|out| stdout(&out)).unwrap()
    };
    // An agent's shell there leaves the terminal in its session's file,
    herdr("t8k", Some("herdr-1"), &["add", "Mine"]);
    assert_eq!(env.session_file("herdr-1").unwrap()["pane"], "herdr:t8k");
    // which a prompt or bar in that terminal finds the session by.
    let found: Value = serde_json::from_str(&herdr("t8k", None, &["status", "--json"])).unwrap();
    assert_eq!(found["scope"], "pane");
    assert_eq!(found["session"], "herdr-1");
    assert_eq!(found["open"], 1);
    // Another terminal, where no session ran, shows the workspace's.
    let found: Value = serde_json::from_str(&herdr("t9v", None, &["status", "--json"])).unwrap();
    assert_eq!(found["scope"], "workspace");
    assert_eq!(found["open"], 4);
}

#[test]
fn it_changes_nothing_however_often_it_runs() {
    let env = Env::new();
    env.session(CC, &["add", "Alpha", "Beta"]);
    let file = env.session_file(CC);
    let used = fs::metadata(env.session_path(CC))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(plain_status(&env, &["--session", CC]), "2 open · now\n");
    assert_eq!(plain_status(&env, &[]), "2 open · now\n");
    assert_eq!(env.session_file(CC), file);
    let after = fs::metadata(env.session_path(CC))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(after, used);
}

#[test]
fn a_day_old_is_amber_and_three_coral_where_color_shows() {
    let env = Env::new();
    for (age, color) in [
        (DAY - 600, None),
        (DAY + 600, Some(AMBER)),
        (3 * DAY - 600, Some(AMBER)),
        (3 * DAY + 600, Some(CORAL)),
    ] {
        save(&env, CC, &[60, age], json!({}));
        let plain = plain_status(&env, &["--color=never"]);
        assert!(
            plain.starts_with("2 open · ") && !plain.contains('\x1b'),
            "{plain}"
        );
        let colored = match color {
            Some(color) => format!("{color}{}{RESET}\n", plain.trim_end()),
            None => plain.clone(),
        };
        assert_eq!(plain_status(&env, &["--color=always"]), colored);
        assert_eq!(plain_status(&env, &["--color", "always"]), colored);
        // Into a pipe, none unless asked.
        assert_eq!(plain_status(&env, &[]), plain);
        assert_eq!(plain_status(&env, &["--color=auto"]), plain);
    }
    // NO_COLOR holds wherever color would show by itself.
    let mut command = env.command(&env.work());
    command.env("NO_COLOR", "1");
    let line = status(command, &[], Some(&json!({ "session_id": CC }).to_string()));
    assert_eq!(line, "2 open · 3d\n");
}

#[test]
fn each_run_leaves_the_time_unless_the_agent_shows_the_count_itself() {
    let env = Env::new();
    let seen = env.state_dir().join("status-seen");
    // An integration with a surface of its own speaks for its agent alone.
    let mut command = env.command(&env.work());
    command.env("DOGEAR_SURFACE", "1");
    status(command, &[], None);
    assert!(!seen.exists());

    let start = now();
    plain_status(&env, &[]);
    let left: u64 = fs::read_to_string(&seen).unwrap().trim().parse().unwrap();
    assert!((start..=now()).contains(&left), "{left}");
    // A status line runs often: within the hour the file is left alone.
    fs::write(&seen, format!("{}\n", start - 600)).unwrap();
    plain_status(&env, &["--json"]);
    assert_eq!(
        fs::read_to_string(&seen).unwrap(),
        format!("{}\n", start - 600)
    );
    fs::write(&seen, format!("{}\n", start - 3700)).unwrap();
    plain_status(&env, &[]);
    let left: u64 = fs::read_to_string(&seen).unwrap().trim().parse().unwrap();
    assert!(left >= start, "{left}");
}

#[test]
fn a_stdin_left_open_and_silent_is_not_waited_for() {
    let env = sessions();
    let mut child = env
        .command(&env.work())
        .arg("status")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    // The pipe stays open until the line is read.
    let stdin = child.stdin.take();
    let mut line = String::new();
    std::io::Read::read_to_string(child.stdout.as_mut().unwrap(), &mut line).unwrap();
    assert!(start.elapsed() < Duration::from_secs(10));
    assert_eq!(line, "3 open · 2d\n");
    drop(stdin);
    assert!(child.wait().unwrap().success());
}
