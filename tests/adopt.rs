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

const T: Option<&str> = Some("t8k");
const T3: Option<&str> = Some("rig/t3");
const NONE_LEFT: &str = "dogear: no orphaned dogears\n";

/// What a bare `adopt` says where no Herdr terminal tells a session
/// still running from one that ended.
const WHICH: &str = "dogear: outside Herdr a session still running looks like one that ended; say which to take by its <id-prefix>, or --all\n";

/// A session of Claude Code's as `adopt` lists it, last active as `when`
/// says.
fn header(id: &str, when: &str) -> String {
    let short: String = id.chars().take(8).collect();
    format!("claude-code {short} · {when} · claude --resume {id}\n")
}

/// `dogear` as the agent session `id` runs it in `cwd`.
fn run_in(env: &Env, id: &str, terminal: Option<&str>, cwd: &Path, args: &[&str]) -> Output {
    env.command(terminal, cwd)
        .env("CLAUDE_CODE_SESSION_ID", id)
        .args(args)
        .output()
        .unwrap()
}

/// The same in the workspace: its exit code, stdout and stderr.
fn run(env: &Env, id: &str, terminal: Option<&str>, args: &[&str]) -> (i32, String, String) {
    read(&run_in(env, id, terminal, &env.work(), args))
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

/// Three sessions of the workspace ended outside Herdr, `new-1` last.
fn three(env: &Env) {
    for (id, minutes) in [("mid-1", 125), ("old-1", 3 * 24 * 60), ("new-1", 5)] {
        env.session(id, None, &["add", &format!("Dogear of {id}")]);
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
    run_in(&env, "a", None, &env.work().join("sub"), &["add", "Alpha"]);
    assert_eq!(env.session_file("a").unwrap()["workspace"], workspace(&env));

    let tree = worktree(&env);
    run_in(&env, "b", None, &tree, &["add", "Beta"]);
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
    assert_eq!(env.session("a", None, &["list"]), "1. Alpha\n");
    assert_eq!(env.session_file("a").unwrap()["workspace"], workspace(&env));
    // One with no dogears still leaves no file.
    env.session("b", None, &["list"]);
    env.session("b", None, &["clear"]);
    assert_eq!(env.session_file("b"), None);
}

#[test]
fn a_worktree_s_dogears_are_its_own() {
    let env = Env::new();
    let tree = worktree(&env);
    run_in(&env, "main", None, &env.work(), &["add", "Main's"]);
    run_in(&env, "worker", None, &tree, &["add", "Worker's"]);
    assert_eq!(
        read(&run_in(&env, "next", None, &tree, &["adopt", "--all"])),
        ok("1. Worker's\n", "")
    );
    assert_eq!(
        run(&env, "next-2", None, &["adopt", "--all"]),
        ok("1. Main's\n", "")
    );
}

#[test]
fn adopting_keeps_times_skips_duplicates_mirrors_and_removes_the_file() {
    let env = Env::new();
    let dogears = json!([{ "t": "Pick A or B", "at": 1700 }, { "t": "SHIP IT", "at": 1800 }]);
    let file = json!({ "session": "a", "workspace": workspace(&env), "dogears": dogears });
    save(&env, "a", &file, 5);
    env.session("b", T, &["add", "Ship it"]);
    assert_eq!(
        run(&env, "b", T, &["adopt"]),
        ok("1. Ship it\n2. Pick A or B\n", "")
    );
    let saved = env.session_file("b").unwrap();
    assert_eq!(saved["dogears"][1]["at"], 1700);
    assert_eq!(env.label_texts("t8k"), ["Ship it", "Pick A or B"]);
    assert_eq!(
        env.mirror("t8k").unwrap(),
        json!({ "session": "b", "dogears": saved["dogears"] })
    );
    assert_eq!(env.session_file("a"), None);
}

#[test]
fn a_chain_of_adoptions_leaves_the_last_file_alone() {
    let env = Env::new();
    env.session("a", T, &["add", "Alpha"]);
    assert_eq!(run(&env, "b", T, &["adopt"]), ok("1. Alpha\n", ""));
    env.session("b", T, &["add", "Beta"]);
    assert_eq!(run(&env, "c", T, &["adopt"]), ok("1. Alpha\n2. Beta\n", ""));
    let sessions = env.state_dir().join("sessions");
    let files: Vec<_> = fs::read_dir(sessions)
        .unwrap()
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(files, ["c.json"]);
}

#[test]
fn a_session_live_in_another_terminal_is_no_orphan() {
    let env = Env::new();
    env.session("a", T3, &["add", "Alpha"]);
    let file = env.session_file("a");
    for args in [
        &["adopt"][..],
        &["adopt", "--all"],
        &["adopt", "--list"],
        &["adopt", "--drop"],
        &["adopt", "--drop", "--all"],
    ] {
        assert_eq!(run(&env, "b", T, args), ok("", NONE_LEFT), "{args:?}");
    }
    assert_eq!(run(&env, "b", T, &["adopt", "a"]).0, 1);
    assert_eq!(env.session_file("a"), file);
}

#[test]
fn a_session_whose_terminal_finished_is_an_orphan() {
    let env = Env::new();
    env.session("a", T3, &["add", "Alpha", "Beta"]);
    env.dismiss_all_but("rig/t3", &["Beta"]);
    env.finish("rig/t3");
    assert_eq!(run(&env, "b", T, &["adopt"]), ok("1. Beta\n", ""));
    // They moved: nothing is left there to be taken again.
    assert_eq!(env.label("rig/t3"), None);
    assert_eq!(env.mirror("rig/t3"), None);
}

#[test]
fn a_session_whose_terminal_is_gone_is_an_orphan() {
    let env = Env::new();
    env.session("a", T3, &["add", "Alpha"]);
    let mut state = env.state();
    state.as_object_mut().unwrap().remove("rig/t3");
    env.set_state(&state);
    assert_eq!(run(&env, "b", T, &["adopt"]), ok("1. Alpha\n", ""));
}

#[test]
fn a_session_whose_terminal_shows_another_s_is_an_orphan() {
    let env = Env::new();
    env.session("a", T3, &["add", "Alpha"]);
    env.session("other", T3, &["add", "Other's"]);
    assert_eq!(run(&env, "b", T, &["adopt"]), ok("1. Alpha\n", ""));
    // The other's label is its own.
    assert_eq!(env.label_texts("rig/t3"), ["Other's"]);
}

#[test]
fn without_hc_a_session_that_had_a_terminal_is_an_orphan() {
    let env = Env::new();
    env.session("a", T3, &["add", "Alpha"]);
    let out = env
        .command(None, &env.work())
        .env("CLAUDE_CODE_SESSION_ID", "b")
        .env("HC_BIN", "/nonexistent/hc")
        .args(["adopt", "a"])
        .output()
        .unwrap();
    assert_eq!(read(&out), ok("1. Alpha\n", ""));
}

#[test]
fn what_changed_on_a_crashed_session_s_label_holds() {
    let env = Env::new();
    env.session("a", T, &["add", "Alpha", "Beta"]);
    env.dismiss_all_but("t8k", &["Beta"]);
    env.session("other", T3, &["--terminal", "t8k", "add", "Handed"]);
    assert_eq!(run(&env, "b", T, &["adopt"]).1, "1. Handed\n2. Beta\n");
    assert_eq!(env.session_file("a"), None);
    assert_eq!(env.mirror("t8k").unwrap()["session"], "b");
}

#[test]
fn a_crashed_session_whose_dogears_were_all_dismissed_is_no_orphan() {
    let env = Env::new();
    env.session("a", T, &["add", "Alpha"]);
    env.dismiss_all_but("t8k", &[]);
    assert_eq!(run(&env, "b", T, &["adopt"]), ok("", NONE_LEFT));
}

#[test]
fn a_file_without_a_workspace_matches_by_its_terminal() {
    let env = Env::new();
    let file = |id: &str, terminal: &str| json!({ "session": id, "terminal": terminal, "dogears": ["Alpha"] });
    save(&env, "elsewhere", &file("elsewhere", "t9v"), 1);
    assert_eq!(run(&env, "b", None, &["adopt"]), ok("", NONE_LEFT));
    assert_eq!(run(&env, "b", T, &["adopt"]), ok("", NONE_LEFT));
    save(&env, "here", &file("here", "t8k"), 5);
    assert_eq!(run(&env, "b", T, &["adopt"]), ok("1. Alpha\n", ""));
    assert_eq!(env.session_file("here"), None);
    assert!(env.session_file("elsewhere").is_some());
}

#[test]
fn the_newest_is_adopted_and_the_rest_counted() {
    let env = Env::new();
    three(&env);
    assert_eq!(
        run(&env, "b", T, &["adopt"]),
        ok(
            "1. Dogear of new-1\n",
            "dogear: 2 older orphaned sessions remain (run `dogear adopt --list`)\n"
        )
    );
    assert_eq!(
        run(&env, "b", T, &["adopt"]),
        ok(
            "1. Dogear of new-1\n2. Dogear of mid-1\n",
            "dogear: 1 older orphaned session remains (run `dogear adopt --list`)\n"
        )
    );
    assert_eq!(run(&env, "b", T, &["adopt"]).2, "");
    assert_eq!(run(&env, "b", T, &["adopt"]), ok("", NONE_LEFT));
}

#[test]
fn one_from_the_same_terminal_comes_first() {
    let env = Env::new();
    env.session("here", T, &["add", "Here"]);
    age(&env, "here", 60);
    env.session("newer", None, &["add", "Newer"]);
    assert_eq!(run(&env, "b", T, &["adopt"]).1, "1. Here\n");
}

#[test]
fn list_shows_each_and_changes_nothing() {
    let env = Env::new();
    three(&env);
    let long = "0198c0de-aaaa-7000-8000-000000000001";
    env.session(long, None, &["add", "Alpha", "Beta"]);
    let listed = [
        header(long, "active now") + "  Alpha\n  Beta\n",
        header("new-1", "active 5m ago") + "  Dogear of new-1\n",
        header("mid-1", "active 2h ago") + "  Dogear of mid-1\n",
        header("old-1", "active 3d ago") + "  Dogear of old-1\n",
    ]
    .concat();
    for _ in 0..2 {
        assert_eq!(run(&env, "b", None, &["adopt", "--list"]), ok(&listed, ""));
    }
    assert_eq!(env.session_file("b"), None);
}

#[test]
fn one_is_adopted_by_the_start_of_its_id() {
    let env = Env::new();
    three(&env);
    env.session("mid-2", None, &["add", "Dogear of mid-2"]);
    assert_eq!(
        run(&env, "b", None, &["adopt", "old"]),
        ok("1. Dogear of old-1\n", "")
    );
    assert_eq!(
        run(&env, "b", None, &["adopt", "nope"]),
        (
            1,
            String::new(),
            "dogear: no orphaned session starts with \"nope\"\n".into()
        )
    );
    assert_eq!(
        run(&env, "b", None, &["adopt", "mid"]),
        (
            1,
            String::new(),
            "dogear: \"mid\" matches 2 orphaned sessions: mid-2, mid-1\n".into()
        )
    );
    // A whole id is never ambiguous.
    env.session("mid-22", None, &["add", "Dogear of mid-22"]);
    assert_eq!(run(&env, "b", None, &["adopt", "mid-2"]).0, 0);
    assert_eq!(env.session_file("mid-2"), None);
    assert!(env.session_file("mid-22").is_some());
}

#[test]
fn all_are_adopted_oldest_first() {
    let env = Env::new();
    three(&env);
    // From this terminal, so first to be adopted, but not the oldest.
    env.session("here", T, &["add", "Dogear of here"]);
    age(&env, "here", 60);
    assert_eq!(
        run(&env, "b", T, &["adopt", "--all"]),
        ok(
            "1. Dogear of old-1\n2. Dogear of mid-1\n3. Dogear of here\n4. Dogear of new-1\n",
            ""
        )
    );
    for id in ["old-1", "mid-1", "here", "new-1"] {
        assert_eq!(env.session_file(id), None);
    }
}

#[test]
fn dropping_removes_files_and_leaves_the_ledger() {
    let env = Env::new();
    three(&env);
    env.session("extra", None, &["add", "Dogear of extra"]);
    env.session("b", None, &["add", "Mine"]);
    let dropped = |id: &str, when: &str| format!("Dropped {}  Dogear of {id}\n", header(id, when));
    assert_eq!(
        run(&env, "b", T, &["adopt", "--drop"]),
        ok(&dropped("extra", "active now"), "")
    );
    assert_eq!(
        run(&env, "b", None, &["adopt", "--drop", "mid"]).1,
        dropped("mid-1", "active 2h ago")
    );
    assert_eq!(run(&env, "b", None, &["adopt", "--drop", "nope"]).0, 1);
    assert!(env.session_file("new-1").is_some() && env.session_file("old-1").is_some());
    assert_eq!(run(&env, "b", None, &["adopt", "--all", "--drop"]).0, 0);
    for id in ["extra", "mid-1", "new-1", "old-1"] {
        assert_eq!(env.session_file(id), None);
    }
    assert_eq!(env.session("b", None, &["list"]), "1. Mine\n");
    assert_eq!(
        run(&env, "b", None, &["adopt", "--drop", "--all"]),
        ok("", NONE_LEFT)
    );
}

#[test]
fn a_person_in_a_shell_adopts_too() {
    let env = Env::new();
    env.session("a", None, &["add", "Alpha"]);
    // Outside Herdr, into the workspace's own ledger.
    assert_eq!(env.ok(None, &["adopt", "a"]), "1. Alpha\n");
    assert_eq!(env.ok(None, &["list"]), "1. Alpha\n");
    assert_eq!(env.session_file("a"), None);
}

#[test]
fn outside_herdr_a_bare_adopt_takes_none_and_says_which_there_are() {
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
    // A session in no terminal, and a person in a shell, to take or drop.
    for args in [&["adopt"][..], &["adopt", "--drop"]] {
        assert_eq!(
            run(&env, "b", None, args),
            (1, listed.clone(), WHICH.into()),
            "{args:?}"
        );
        assert_eq!(
            read(&env.run(None, args)),
            (1, listed.clone(), WHICH.into())
        );
    }
    assert_eq!(files(), before);
    assert_eq!(env.session_file("b"), None);
    assert!(env.ledgers().is_empty());
    // With none to take there is nothing to choose.
    let other = env.dir.path().join("other");
    fs::create_dir_all(&other).unwrap();
    let out = env.command(None, &other).arg("adopt").output().unwrap();
    assert_eq!(read(&out), ok("", NONE_LEFT));
    // Said which, or all, it takes them.
    assert_eq!(run(&env, "b", None, &["adopt", "new"]).0, 0);
    // To a person, the session that took one looks ended too.
    assert_eq!(
        env.ok(None, &["adopt", "--all"]),
        "1. Dogear of old-1\n2. Dogear of mid-1\n3. Dogear of new-1\n"
    );
}

#[test]
fn what_a_person_adopts_in_a_crashed_session_s_tab_outlives_its_file() {
    let env = Env::new();
    env.session("a", T, &["add", "Alpha"]);
    assert_eq!(env.ok(T, &["adopt"]), "1. Alpha\n");
    assert_eq!(env.session_file("a"), None);
    // The label is the only copy now, so the next session takes it.
    assert_eq!(env.session("b", T, &["list"]), "1. Alpha\n");
}

#[test]
fn a_session_naming_a_terminal_never_adopts_itself() {
    let env = Env::new();
    env.session("a", None, &["add", "Alpha"]);
    assert_eq!(
        run(&env, "a", None, &["--terminal", "t8k", "adopt"]),
        ok("", NONE_LEFT)
    );
    assert!(env.session_file("a").is_some());
}

#[test]
fn other_arguments_are_a_usage_error() {
    let env = Env::new();
    env.session("a", None, &["add", "Alpha"]);
    for args in [
        &["adopt", "a", "b"][..],
        &["adopt", "a", "--all"],
        &["adopt", "--list", "--drop"],
        &["adopt", "--nope"],
        &["adopt", " "],
    ] {
        let (code, _, stderr) = run(&env, "b", None, args);
        assert_eq!(code, 2, "{args:?}");
        assert!(stderr.starts_with("Usage: dogear"), "{stderr}");
    }
    assert!(env.session_file("a").is_some());
}
