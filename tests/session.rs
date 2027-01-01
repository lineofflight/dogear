//! An agent session's own ledger: a file found by the session's id, so
//! the dogears follow the session wherever it is resumed, in whichever
//! terminal.

mod common;

use common::Env;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

const S: &str = "5e55-10";

/// Makes `path` look last used `days` ago.
fn age(path: &Path, days: u64) {
    let used = SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60);
    let file = fs::File::options().append(true).open(path).unwrap();
    file.set_modified(used).unwrap();
}

/// stdout of `dogear <args>` as the session `id` runs it in the pane
/// `var` names `pane`, each dogear without its id and age.
fn in_pane(env: &Env, id: &str, var: &str, pane: &str, args: &[&str]) -> String {
    let out = env
        .command(&env.work())
        .env("CLAUDE_CODE_SESSION_ID", id)
        .env(var, pane)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success());
    common::plain(&String::from_utf8(out.stdout).unwrap())
}

#[test]
fn resumed_it_has_the_same_dogears() {
    let env = Env::new();
    env.session(S, &["add", "Pick A or B", "Parked: evals"]);
    assert_eq!(
        env.session(S, &["list"]),
        "1. Pick A or B\n2. Parked: evals\n"
    );

    let file = env.session_file(S).unwrap();
    assert_eq!(file["session"], S);
    assert_eq!(file["dogears"][0]["t"], "Pick A or B");
    assert!(file["dogears"][0]["at"].is_u64());
    // No workspace's ledger was made, and another session has none of it.
    assert!(env.ledgers().is_empty());
    assert_eq!(env.session("another", &["list"]), "");
}

#[test]
fn a_fresh_session_starts_empty_and_an_earlier_one_keeps_its_own() {
    let env = Env::new();
    env.session("earlier", &["add", "Pick A or B", "Parked: evals"]);
    let earlier = env.session_file("earlier");

    assert_eq!(env.session(S, &["list"]), "");
    assert_eq!(env.session_file(S), None);
    assert_eq!(env.session(S, &["add", "Mine"]), "1. Mine\n");
    assert_eq!(env.session_file("earlier"), earlier);

    // Resumed, the earlier one has its own back, and the other keeps its.
    assert_eq!(
        env.session("earlier", &["list"]),
        "1. Pick A or B\n2. Parked: evals\n"
    );
    assert_eq!(env.session(S, &["list"]), "1. Mine\n");
}

#[test]
fn inside_herdr_a_session_keeps_its_file_as_anywhere_and_names_its_terminal_as_a_pane() {
    let env = Env::new();
    let herdr = |args: &[&str]| in_pane(&env, S, "HC_TERMINAL_ID", "t8k", args);
    assert_eq!(herdr(&["add", "Pick A or B"]), "1. Pick A or B\n");
    let file = env.session_file(S).unwrap();
    assert_eq!(file["pane"], "herdr:t8k");
    // Nothing else of Herdr is kept, and nothing of it asked: there is
    // no `hc` here to ask.
    assert!(file.get("terminal").is_none());

    // The file is the ledger wherever the session goes next.
    assert_eq!(env.session(S, &["list"]), "1. Pick A or B\n");
    assert_eq!(env.session_file(S).unwrap()["pane"], "herdr:t8k");
    in_pane(&env, S, "REX_BLOCK", "block:1", &["done", "pick"]);
    assert_eq!(herdr(&["list"]), "");
    assert_eq!(env.session_file(S), None);

    // A background job has its daemon's terminal, not one of its own.
    let out = env
        .command(&env.work())
        .env("CLAUDE_CODE_SESSION_ID", "job")
        .env("HC_TERMINAL_ID", "t8k")
        .env("CLAUDE_JOB_DIR", env.dir.path().join("jobs/a1"))
        .args(["add", "From a job"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(env.session_file("job").unwrap().get("pane").is_none());
}

#[test]
fn a_session_s_pane_follows_it_from_one_terminal_to_another() {
    let env = Env::new();
    in_pane(&env, S, "HC_TERMINAL_ID", "t8k", &["add", "Pick A or B"]);
    in_pane(&env, S, "TMUX_PANE", "%4", &["list"]);
    assert_eq!(env.session_file(S).unwrap()["pane"], "tmux:%4");
}

#[test]
fn without_a_session_id_it_is_the_workspace_s_file() {
    let env = Env::new();
    env.ok(&["add", "In the workspace"]);
    assert_eq!(env.ok(&["list"]), "1. In the workspace\n");
    assert_eq!(env.ledgers().len(), 1);
    assert!(!env.state_dir().join("sessions").exists());

    // A blank id is none.
    let out = env
        .command(&env.work())
        .env("CLAUDE_CODE_SESSION_ID", " ")
        .arg("list")
        .output()
        .unwrap();
    assert_eq!(
        common::plain(&String::from_utf8_lossy(&out.stdout)),
        "1. In the workspace\n"
    );
}

#[test]
fn clear_empties_the_file() {
    let env = Env::new();
    env.session(S, &["add", "One", "Two"]);
    env.session(S, &["clear"]);
    assert_eq!(env.session_file(S), None);
    assert_eq!(env.session(S, &["list"]), "");
}

#[test]
fn antigravity_codex_and_pi_name_their_sessions_too() {
    let env = Env::new();
    for (var, id) in [
        ("ANTIGRAVITY_CONVERSATION_ID", "agy-1"),
        ("CODEX_THREAD_ID", "codex-1"),
        ("PI_SESSION_ID", "pi-1"),
    ] {
        let run = |args: &[&str]| {
            let out = env
                .command(&env.work())
                .env(var, id)
                .args(args)
                .output()
                .unwrap();
            common::plain(&String::from_utf8(out.stdout).unwrap())
        };
        run(&["add", id]);
        assert_eq!(run(&["list"]), format!("1. {id}\n"));
        assert_eq!(env.session_file(id).unwrap()["dogears"][0]["t"], id);
    }
}

#[test]
fn a_session_id_is_made_safe_for_a_file_name() {
    let env = Env::new();
    env.session("../up one", &["add", "Safe"]);
    assert_eq!(
        env.session_file(".._up_one").unwrap()["dogears"][0]["t"],
        "Safe"
    );
    assert_eq!(env.session("../up one", &["list"]), "1. Safe\n");
}

#[test]
fn a_corrupt_file_reads_as_empty_and_starts_over() {
    let env = Env::new();
    env.session(S, &["add", "One"]);
    fs::write(env.session_path(S), "{not-valid-json").unwrap();
    assert_eq!(env.session(S, &["list"]), "");
    assert_eq!(env.session(S, &["add", "Two"]), "1. Two\n");
}

#[test]
fn a_read_leaves_a_file_with_only_old_fields_on_disk() {
    let env = Env::new();
    let path = env.session_path(S);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let old = r#"{"session":"5e55-10","loops":[{"t":"Old","at":1}],"terminal":"herdr:t1"}"#;
    fs::write(&path, old).unwrap();
    assert_eq!(env.session(S, &["list"]), "");
    assert_eq!(fs::read_to_string(&path).unwrap(), old);
}

#[test]
fn files_of_sessions_unused_for_a_month_go_when_another_is_written() {
    let env = Env::new();
    env.session("ended", &["add", "Never closed"]);
    env.session("idle", &["add", "Still wanted"]);
    env.session("recent", &["add", "Last week's"]);
    age(&env.session_path("ended"), 31);
    age(&env.session_path("idle"), 31);
    age(&env.session_path("recent"), 29);

    // A read counts as use, and removes nothing.
    assert_eq!(env.session("idle", &["list"]), "1. Still wanted\n");
    assert!(env.session_file("ended").is_some());

    env.session(S, &["add", "New"]);
    assert_eq!(env.session_file("ended"), None);
    assert!(env.session_file("idle").is_some());
    assert!(env.session_file("recent").is_some());
    assert!(env.session_file(S).is_some());
}
