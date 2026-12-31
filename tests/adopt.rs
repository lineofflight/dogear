//! `dogear adopt`: the dogears of sessions that ended without closing them,
//! taken on or dropped from another session of the same workspace. What
//! a run printed is read with each dogear's id and age taken off.

mod common;

use common::{Env, plain};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::{Duration, SystemTime};

const NONE_LEFT: &str = "dogear: no orphaned dogears\n";

/// What a bare `adopt` says: nothing tells a session still running from
/// one that ended.
const WHICH: &str = "dogear: a session still running looks like one that ended; say which to take by its <id-prefix>, or --all\n";

/// A session of Claude Code's as `adopt` lists it, last active as `when`
/// says.
fn header(id: &str, when: &str) -> String {
    let short: String = id.chars().take(8).collect();
    format!("claude-code {short} · {when} · claude --resume {id}\n")
}

/// `dogear` as the agent session `id` runs it in `cwd`.
fn run_in(env: &Env, id: &str, cwd: &Path, args: &[&str]) -> Output {
    env.command(cwd)
        .env("CLAUDE_CODE_SESSION_ID", id)
        .args(args)
        .output()
        .unwrap()
}

/// The same in the workspace: its exit code, stdout and stderr.
fn run(env: &Env, id: &str, args: &[&str]) -> (i32, String, String) {
    read(&run_in(env, id, &env.work(), args))
}

fn read(out: &Output) -> (i32, String, String) {
    (
        out.status.code().unwrap(),
        plain(&String::from_utf8(out.stdout.clone()).unwrap()),
        String::from_utf8(out.stderr.clone()).unwrap(),
    )
}

fn ok(stdout: &str, stderr: &str) -> (i32, String, String) {
    (0, stdout.into(), stderr.into())
}

/// Makes the session `id`'s file look last used `minutes` ago.
fn age(env: &Env, id: &str, minutes: u64) {
    let used = SystemTime::now() - Duration::from_secs(minutes * 60);
    let path = env.session_path(id);
    let file = fs::File::options().append(true).open(path).unwrap();
    file.set_modified(used).unwrap();
}

/// Writes a session's file outright, last used `minutes` ago.
fn save(env: &Env, id: &str, file: &Value, minutes: u64) {
    let path = env.session_path(id);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, file.to_string()).unwrap();
    age(env, id, minutes);
}

fn workspace(env: &Env) -> String {
    let root = env.work().canonicalize().unwrap();
    root.to_string_lossy().into_owned()
}

/// Three sessions of the workspace that ended, `new-1` last.
fn three(env: &Env) {
    for (id, minutes) in [("mid-1", 125), ("old-1", 3 * 24 * 60), ("new-1", 5)] {
        env.session(id, &["add", &format!("Dogear of {id}")]);
        age(env, id, minutes);
    }
}

fn worktree(env: &Env) -> PathBuf {
    let dir = env.work().join(".worktrees").join("feature");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(".git"), "gitdir: elsewhere\n").unwrap();
    dir
}

#[test]
fn a_session_s_file_names_its_workspace() {
    let env = Env::new();
    run_in(&env, "a", &env.work().join("sub"), &["add", "Alpha"]);
    assert_eq!(env.session_file("a").unwrap()["workspace"], workspace(&env));

    let tree = worktree(&env);
    run_in(&env, "b", &tree, &["add", "Beta"]);
    assert_eq!(
        env.session_file("b").unwrap()["workspace"],
        tree.canonicalize().unwrap().to_string_lossy().as_ref()
    );
}

#[test]
fn a_file_without_a_workspace_gets_one_at_the_next_read() {
    let env = Env::new();
    save(
        &env,
        "a",
        &json!({ "session": "a", "dogears": ["Alpha"] }),
        5,
    );
    assert_eq!(env.session("a", &["list"]), "1. Alpha\n");
    assert_eq!(env.session_file("a").unwrap()["workspace"], workspace(&env));
    // One with no dogears still leaves no file.
    env.session("b", &["list"]);
    env.session("b", &["clear"]);
    assert_eq!(env.session_file("b"), None);
}

#[test]
fn a_worktree_s_dogears_are_its_own() {
    let env = Env::new();
    let tree = worktree(&env);
    run_in(&env, "main", &env.work(), &["add", "Main's"]);
    run_in(&env, "worker", &tree, &["add", "Worker's"]);
    assert_eq!(
        read(&run_in(&env, "next", &tree, &["adopt", "--all"])),
        ok("1. Worker's\n", "")
    );
    assert_eq!(
        run(&env, "next-2", &["adopt", "--all"]),
        ok("1. Main's\n", "")
    );
}

#[test]
fn adopting_keeps_times_skips_duplicates_and_removes_the_file() {
    let env = Env::new();
    let dogears = json!([{ "t": "Pick A or B", "at": 1700 }, { "t": "SHIP IT", "at": 1800 }]);
    let file = json!({ "session": "a", "workspace": workspace(&env), "dogears": dogears });
    save(&env, "a", &file, 5);
    env.session("b", &["add", "Ship it"]);
    assert_eq!(
        run(&env, "b", &["adopt", "a"]),
        ok("1. Ship it\n2. Pick A or B\n", "")
    );
    assert_eq!(env.session_file("b").unwrap()["dogears"][1]["at"], 1700);
    assert_eq!(env.session_file("a"), None);
}

#[test]
fn a_chain_of_adoptions_leaves_the_last_file_alone() {
    let env = Env::new();
    env.session("a", &["add", "Alpha"]);
    assert_eq!(run(&env, "b", &["adopt", "a"]), ok("1. Alpha\n", ""));
    env.session("b", &["add", "Beta"]);
    assert_eq!(
        run(&env, "c", &["adopt", "b"]),
        ok("1. Alpha\n2. Beta\n", "")
    );
    let sessions = env.state_dir().join("sessions");
    let files: Vec<_> = fs::read_dir(sessions)
        .unwrap()
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(files, ["c.json"]);
}

#[test]
fn a_file_without_a_workspace_is_no_workspace_s_orphan() {
    let env = Env::new();
    // From before files named their workspace, or written by hand.
    save(
        &env,
        "old",
        &json!({ "session": "old", "dogears": ["Alpha"] }),
        5,
    );
    assert_eq!(run(&env, "b", &["adopt", "--all"]), ok("", NONE_LEFT));
    assert!(env.session_file("old").is_some());
}

#[test]
fn a_session_never_adopts_itself() {
    let env = Env::new();
    env.session("a", &["add", "Alpha"]);
    assert_eq!(run(&env, "a", &["adopt", "--all"]), ok("", NONE_LEFT));
    assert_eq!(
        run(&env, "a", &["--session", "a", "adopt", "--all"]),
        ok("", NONE_LEFT)
    );
    assert!(env.session_file("a").is_some());
}

#[test]
fn list_shows_each_and_changes_nothing() {
    let env = Env::new();
    three(&env);
    let long = "0198c0de-aaaa-7000-8000-000000000001";
    env.session(long, &["add", "Alpha", "Beta"]);
    let listed = [
        header(long, "active now") + "  Alpha\n  Beta\n",
        header("new-1", "active 5m ago") + "  Dogear of new-1\n",
        header("mid-1", "active 2h ago") + "  Dogear of mid-1\n",
        header("old-1", "active 3d ago") + "  Dogear of old-1\n",
    ]
    .concat();
    for _ in 0..2 {
        assert_eq!(run(&env, "b", &["adopt", "--list"]), ok(&listed, ""));
    }
    assert_eq!(env.session_file("b"), None);
}

#[test]
fn one_is_adopted_by_the_start_of_its_id() {
    let env = Env::new();
    three(&env);
    env.session("mid-2", &["add", "Dogear of mid-2"]);
    assert_eq!(
        run(&env, "b", &["adopt", "old"]),
        ok("1. Dogear of old-1\n", "")
    );
    assert_eq!(
        run(&env, "b", &["adopt", "nope"]),
        (
            1,
            String::new(),
            "dogear: no orphaned session starts with \"nope\"\n".into()
        )
    );
    assert_eq!(
        run(&env, "b", &["adopt", "mid"]),
        (
            1,
            String::new(),
            "dogear: \"mid\" matches 2 orphaned sessions: mid-2, mid-1\n".into()
        )
    );
    // A whole id is never ambiguous.
    env.session("mid-22", &["add", "Dogear of mid-22"]);
    assert_eq!(run(&env, "b", &["adopt", "mid-2"]).0, 0);
    assert_eq!(env.session_file("mid-2"), None);
    assert!(env.session_file("mid-22").is_some());
}

#[test]
fn all_are_adopted_oldest_first() {
    let env = Env::new();
    three(&env);
    assert_eq!(
        run(&env, "b", &["adopt", "--all"]),
        ok(
            "1. Dogear of old-1\n2. Dogear of mid-1\n3. Dogear of new-1\n",
            ""
        )
    );
    for id in ["old-1", "mid-1", "new-1"] {
        assert_eq!(env.session_file(id), None);
    }
}

#[test]
fn dropping_removes_files_and_leaves_the_ledger() {
    let env = Env::new();
    three(&env);
    env.session("extra", &["add", "Dogear of extra"]);
    env.session("b", &["add", "Mine"]);
    let dropped = |id: &str, when: &str| format!("Dropped {}  Dogear of {id}\n", header(id, when));
    assert_eq!(
        run(&env, "b", &["adopt", "--drop", "extra"]),
        ok(&dropped("extra", "active now"), "")
    );
    assert_eq!(
        run(&env, "b", &["adopt", "--drop", "mid"]).1,
        dropped("mid-1", "active 2h ago")
    );
    assert_eq!(run(&env, "b", &["adopt", "--drop", "nope"]).0, 1);
    assert!(env.session_file("new-1").is_some() && env.session_file("old-1").is_some());
    assert_eq!(run(&env, "b", &["adopt", "--all", "--drop"]).0, 0);
    for id in ["extra", "mid-1", "new-1", "old-1"] {
        assert_eq!(env.session_file(id), None);
    }
    assert_eq!(env.session("b", &["list"]), "1. Mine\n");
    assert_eq!(
        run(&env, "b", &["adopt", "--drop", "--all"]),
        ok("", NONE_LEFT)
    );
}

#[test]
fn a_person_in_a_shell_adopts_too() {
    let env = Env::new();
    env.session("a", &["add", "Alpha"]);
    // Into the workspace's own ledger.
    assert_eq!(env.ok(&["adopt", "a"]), "1. Alpha\n");
    assert_eq!(env.ok(&["list"]), "1. Alpha\n");
    assert_eq!(env.session_file("a"), None);
}

#[test]
fn a_bare_adopt_takes_none_and_says_which_there_are() {
    let env = Env::new();
    three(&env);
    let files = || ["new-1", "mid-1", "old-1"].map(|id| env.session_file(id));
    let before = files();
    let listed = [
        header("new-1", "active 5m ago") + "  Dogear of new-1\n",
        header("mid-1", "active 2h ago") + "  Dogear of mid-1\n",
        header("old-1", "active 3d ago") + "  Dogear of old-1\n",
    ]
    .concat();
    // A session, a person in a shell, and either inside Herdr, to take
    // or drop.
    for args in [&["adopt"][..], &["adopt", "--drop"]] {
        assert_eq!(
            run(&env, "b", args),
            (1, listed.clone(), WHICH.into()),
            "{args:?}"
        );
        assert_eq!(read(&env.run(args)), (1, listed.clone(), WHICH.into()));
        for session in [Some("b"), None] {
            let mut herdr = env.command(&env.work());
            herdr.env("HC_TERMINAL_ID", "t8k").args(args);
            if let Some(id) = session {
                herdr.env("CLAUDE_CODE_SESSION_ID", id);
            }
            assert_eq!(
                read(&herdr.output().unwrap()),
                (1, listed.clone(), WHICH.into()),
                "{args:?} {session:?}"
            );
        }
    }
    assert_eq!(files(), before);
    assert_eq!(env.session_file("b"), None);
    assert!(env.ledgers().is_empty());
    // With none to take there is nothing to choose.
    let other = env.dir.path().join("other");
    fs::create_dir_all(&other).unwrap();
    let out = env.command(&other).arg("adopt").output().unwrap();
    assert_eq!(read(&out), ok("", NONE_LEFT));
    // Said which, or all, it takes them.
    assert_eq!(run(&env, "b", &["adopt", "new"]).0, 0);
    // To a person, the session that took one looks ended too.
    assert_eq!(
        env.ok(&["adopt", "--all"]),
        "1. Dogear of old-1\n2. Dogear of mid-1\n3. Dogear of new-1\n"
    );
}

#[test]
fn other_arguments_are_a_usage_error() {
    let env = Env::new();
    env.session("a", &["add", "Alpha"]);
    for args in [
        &["adopt", "a", "b"][..],
        &["adopt", "a", "--all"],
        &["adopt", "--list", "--drop"],
        &["adopt", "--nope"],
        &["adopt", " "],
    ] {
        let (code, _, stderr) = run(&env, "b", args);
        assert_eq!(code, 2, "{args:?}");
        assert!(stderr.starts_with("Usage: dogear"), "{stderr}");
    }
    assert!(env.session_file("a").is_some());
}
