//! What a person at a shell sees and closes: with no agent session's id
//! in the environment, the dogears of every session in the workspace, each
//! under its session, beside the command's own ledger. And `--session`,
//! which names one of them to work in.

mod common;

use common::{Env, plain};
use serde_json::{Value, json};
use std::fs;
use std::process::Output;
use std::time::{Duration, SystemTime};

const T: Option<&str> = Some("t8k");
const T3: Option<&str> = Some("rig/t3");

/// A Claude Code session, and a Codex one.
const CC: &str = "3f2a9c1b-0000-4000-8000-000000000001";
const CX: &str = "0199aaaa-1111-7000-8000-000000000002";

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// `dogear` as the Codex session `id` runs it, outside Herdr.
fn codex(env: &Env, id: &str, args: &[&str]) -> String {
    let out = env
        .command(None, &env.work())
        .env("CODEX_THREAD_ID", id)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    plain(&stdout(&out))
}

/// Makes the session `id`'s file look last used `minutes` ago, and
/// returns when that was.
fn age(env: &Env, id: &str, minutes: u64) -> SystemTime {
    let used = SystemTime::now() - Duration::from_secs(minutes * 60);
    let file = fs::File::options()
        .append(true)
        .open(env.session_path(id))
        .unwrap();
    file.set_modified(used).unwrap();
    fs::metadata(env.session_path(id))
        .unwrap()
        .modified()
        .unwrap()
}

/// The ids of the session `id`'s dogears, in order.
fn ids(env: &Env, id: &str) -> Vec<String> {
    let file = env.session_file(id).unwrap();
    let dogears = file["dogears"].as_array().unwrap();
    dogears
        .iter()
        .map(|entry| entry["id"].as_str().unwrap().to_string())
        .collect()
}

/// The texts of the session `id`'s dogears, none where it keeps no file.
fn texts(env: &Env, id: &str) -> Vec<String> {
    let Some(file) = env.session_file(id) else {
        return Vec::new();
    };
    let dogears = file["dogears"].as_array().unwrap();
    dogears
        .iter()
        .map(|entry| entry["t"].as_str().unwrap().to_string())
        .collect()
}

fn header(agent: &str, id: &str, when: &str, resume: &str) -> String {
    let short: String = id.chars().take(8).collect();
    format!("{agent} {short} · {when} · {resume} {id}\n")
}

/// A person's own dogear, a Claude Code session's two and a Codex
/// session's one, the Codex session the longer unused.
fn workspace() -> Env {
    let env = Env::new();
    env.session(CC, None, &["add", "Decide retry limit", "Review PR draft"]);
    codex(&env, CX, &["add", "Rename the CLI"]);
    env.ok(None, &["add", "Pick a name"]);
    age(&env, CC, 18);
    age(&env, CX, 2 * 24 * 60);
    env
}

#[test]
fn a_person_sees_every_session_s_dogears_under_its_session_the_last_used_first() {
    let env = workspace();
    let (cc, cx) = (ids(&env, CC), ids(&env, CX));
    let used = age(&env, CC, 18);
    let own: Value = serde_json::from_str(&env.ok(None, &["list", "--json"])).unwrap();
    let expected = format!(
        "1. [{}] Pick a name (now)\n\n{}  [{}] Decide retry limit (now)\n  [{}] Review PR draft (now)\n\n{}  [{}] Rename the CLI (now)\n",
        own[0]["id"].as_str().unwrap(),
        header("claude-code", CC, "active 18m ago", "claude --resume"),
        cc[0],
        cc[1],
        header("codex", CX, "active 2d ago", "codex resume"),
        cx[0],
    );
    for args in [&[][..], &["list"]] {
        let out = env.run(None, args);
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(stdout(&out), expected);
        assert_eq!(stderr(&out), "");
    }
    // From anywhere in the workspace, and nowhere else.
    let sub = env.command(None, &env.work().join("sub")).output().unwrap();
    assert_eq!(stdout(&sub), expected);
    let other = env.dir.path().join("other");
    fs::create_dir_all(&other).unwrap();
    assert_eq!(stdout(&env.command(None, &other).output().unwrap()), "");
    // Looking is no use of a session's file.
    let modified = fs::metadata(env.session_path(CC)).unwrap().modified();
    assert_eq!(modified.unwrap(), used);

    // A session's own shell sees its own, numbered, and no other's.
    assert_eq!(
        env.session(CC, None, &["list"]),
        "1. Decide retry limit\n2. Review PR draft\n"
    );
    assert_eq!(codex(&env, CX, &[]), "1. Rename the CLI\n");
}

#[test]
fn json_names_each_dogear_s_session_agent_and_how_to_resume_it() {
    let env = workspace();
    let listed: Value = serde_json::from_str(&env.ok(None, &["list", "--json"])).unwrap();
    let (cc, cx) = (ids(&env, CC), ids(&env, CX));
    let at = |n: usize| listed[n]["at"].clone();
    assert!(at(0).is_u64() && at(3).is_u64());
    assert_eq!(
        listed,
        json!([
            { "id": listed[0]["id"], "t": "Pick a name", "at": at(0) },
            {
                "id": cc[0], "t": "Decide retry limit", "at": at(1),
                "session": CC, "agent": "claude-code", "resume": format!("claude --resume {CC}"),
            },
            {
                "id": cc[1], "t": "Review PR draft", "at": at(2),
                "session": CC, "agent": "claude-code", "resume": format!("claude --resume {CC}"),
            },
            {
                "id": cx[0], "t": "Rename the CLI", "at": at(3),
                "session": CX, "agent": "codex", "resume": format!("codex resume {CX}"),
            },
        ])
    );
    // A session's own shell prints its dogears alone, as they are kept.
    let own: Value = serde_json::from_str(&env.session(CC, None, &["list", "--json"])).unwrap();
    assert_eq!(own, env.session_file(CC).unwrap()["dogears"]);
}

#[test]
fn a_session_of_no_known_agent_is_listed_without_a_way_to_resume_it() {
    let env = Env::new();
    let work = env.work().canonicalize().unwrap();
    let file = json!({ "session": "old-1", "workspace": work, "dogears": ["Alpha"] });
    let path = env.session_path("old-1");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, file.to_string()).unwrap();
    age(&env, "old-1", 4 * 60);
    assert_eq!(
        env.ok(None, &[]),
        "session old-1 · active 4h ago\n  Alpha\n"
    );
    // Pi and Antigravity say how, too.
    for (var, agent, resume) in [
        ("PI_SESSION_ID", "pi", "pi --session"),
        (
            "ANTIGRAVITY_CONVERSATION_ID",
            "antigravity",
            "agy --conversation",
        ),
    ] {
        let env = Env::new();
        let added = env
            .command(None, &env.work())
            .env(var, "s-1")
            .args(["add", "Mine"])
            .output()
            .unwrap();
        assert!(added.status.success());
        assert_eq!(
            env.ok(None, &[]),
            format!("{agent} s-1 · active now · {resume} s-1\n  Mine\n")
        );
    }
}

#[test]
fn nothing_a_file_or_label_holds_steers_the_terminal_it_is_printed_to() {
    let env = Env::new();
    let work = env.work().canonicalize().unwrap();
    // A file anyone might have written, its names and dogears with escape
    // sequences in them, and a label the same.
    for id in ["bad-1", "bad-2"] {
        let file = json!({
            "session": id,
            "agent": "\u{1b}[31mcodex\u{7}",
            "workspace": work,
            "dogears": [{ "t": "\u{1b}[2JClear \u{9b}31mscreen\u{1b}]0;title\u{7}" }],
        });
        let path = env.session_path(id);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, file.to_string()).unwrap();
    }
    env.set_label("t8k", &json!(["\u{1b}[31mRed\u{1b}[0m"]).to_string());
    let clean = |out: &Output| {
        let text = format!("{}{}", stdout(out), stderr(out));
        assert!(!text.is_empty());
        assert!(
            !text.chars().any(|c| c.is_control() && c != '\n'),
            "{text:?}"
        );
        text
    };
    let listed = plain(&clean(&env.run(T, &[])));
    assert!(
        listed.starts_with("1. [31mRed[0m\n\n[31mcodex bad-"),
        "{listed}"
    );
    assert!(
        listed.contains("  [2JClear 31mscreen]0;title\n"),
        "{listed}"
    );
    // Asked for what several have, and for a session several are.
    let out = env.run(T, &["done", "clear"]);
    assert_eq!(out.status.code(), Some(1));
    clean(&out);
    clean(&env.run(None, &["--session", "bad", "list"]));
    clean(&env.run(None, &["adopt", "--list"]));
    clean(&env.run(None, &["adopt", "bad"]));
    // What an agent or a person records is cleaned as it is kept.
    let added = env.session("fresh-1", None, &["add", "\u{1b}[31mMine\u{7}"]);
    assert_eq!(added, "1. [31mMine\n");
    assert_eq!(
        env.session_file("fresh-1").unwrap()["dogears"][0]["t"],
        "[31mMine"
    );
}

#[test]
fn inside_herdr_a_person_sees_the_tab_s_label_beside_the_sessions() {
    let env = Env::new();
    env.session(CC, T3, &["add", "Alpha", "Beta"]);
    env.ok(T, &["add", "On this tab"]);
    let listed = format!(
        "1. On this tab\n\n{}  Beta\n",
        header("claude-code", CC, "active now", "claude --resume")
    );
    // What was dismissed on the session's tab is gone here too.
    env.dismiss_all_but("rig/t3", &["Beta"]);
    assert_eq!(env.ok(T, &[]), listed);
    // Its file is as it was: only the session takes a dismissal in.
    assert_eq!(texts(&env, CC), ["Alpha", "Beta"]);
}

#[test]
fn a_tab_that_shows_a_session_s_dogears_lists_them_once() {
    let env = Env::new();
    // A session that crashed here: its dogears are still on the label.
    env.session(CC, T, &["add", "Alpha", "Beta"]);
    let session = format!(
        "{}  Alpha\n  Beta\n",
        header("claude-code", CC, "active now", "claude --resume")
    );
    assert_eq!(env.ok(T, &[]), session);
    // What was handed to the tab since is the session's to take on.
    env.ok(T3, &["--terminal", "t8k", "add", "Handed"]);
    assert_eq!(env.ok(T, &[]), format!("{session}  Handed\n"));
    // Closed from here, it leaves the label, and the session's stay.
    assert_eq!(env.ok(T, &["done", "handed"]), session);
    assert_eq!(env.label_texts("t8k"), ["Alpha", "Beta"]);
    assert_eq!(env.mirror("t8k").unwrap()["session"], CC);
    assert_eq!(texts(&env, CC), ["Alpha", "Beta"]);
}

#[test]
fn done_closes_a_dogear_in_the_session_that_has_it() {
    let env = workspace();
    let cc = ids(&env, CC);
    // By its id, and by text found in it alone, each in its own session.
    let out = env.run(None, &["done", &cc[0], "rename"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(stderr(&out), "");
    assert_eq!(texts(&env, CC), ["Review PR draft"]);
    assert_eq!(env.session_file(CX), None);
    assert_eq!(
        plain(&stdout(&out)),
        format!(
            "1. Pick a name\n\n{}  Review PR draft\n",
            header("claude-code", CC, "active 18m ago", "claude --resume")
        )
    );
    // A number counts in the person's own ledger, never a session's.
    let out = env.run(None, &["done", "2", "1"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(stderr(&out), "dogear: no dogear matches \"2\"\n");
    assert!(env.ledgers().is_empty());
    assert_eq!(texts(&env, CC), ["Review PR draft"]);
    // What was there keeps the session's agent, workspace and pane.
    assert_eq!(env.session_file(CC).unwrap()["agent"], "claude-code");
}

#[test]
fn done_updates_the_tab_of_a_session_still_shown() {
    let env = Env::new();
    env.session(CC, T3, &["add", "Alpha", "Beta"]);
    // From a plain shell, and from another tab.
    assert_eq!(env.run(None, &["done", "alpha"]).status.code(), Some(0));
    assert_eq!(env.label_texts("rig/t3"), ["Beta"]);
    let mirror = env.mirror("rig/t3").unwrap();
    assert_eq!(mirror["session"], CC);
    assert_eq!(mirror["dogears"], env.session_file(CC).unwrap()["dogears"]);
    assert_eq!(env.ok(T, &["done", "beta"]), "");
    assert_eq!(env.label("rig/t3"), None);
    assert_eq!(env.mirror("rig/t3"), None);
    assert_eq!(env.session_file(CC), None);
    assert_eq!(env.label("t8k"), None);
}

#[test]
fn done_closes_nothing_that_several_sessions_have() {
    let env = workspace();
    codex(&env, CX, &["add", "Review PR copy", "Pick a name"]);
    age(&env, CX, 2 * 24 * 60);
    let (cc, cx) = (ids(&env, CC), ids(&env, CX));
    let before = [env.session_file(CC), env.session_file(CX)];
    // Text found in two sessions' dogears, and an id two dogears share: the
    // person's own and Codex's have the same text, so the same id.
    let own: Value = serde_json::from_str(&env.ok(None, &["list", "--json"])).unwrap();
    let shared = own[0]["id"].as_str().unwrap();
    assert_eq!(cx[2], shared);
    let out = env.run(None, &["done", "review", shared, "nowhere"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        format!(
            "dogear: no dogear matches \"nowhere\"\n\
             dogear: \"review\" matches 2 dogears, so none was closed; say which by its id:\n  \
             [{}] Review PR draft (now), in claude-code 3f2a9c1b\n  \
             [{}] Review PR copy (now), in codex 0199aaaa\n\
             dogear: {shared:?} matches 2 dogears, so none was closed; say which by its id:\n  \
             [{shared}] Pick a name (now)\n  \
             [{shared}] Pick a name (now), in codex 0199aaaa\n",
            cc[1], cx[1]
        )
    );
    assert_eq!([env.session_file(CC), env.session_file(CX)], before);
    assert_eq!(env.ledgers().len(), 1);
    // Naming the session says which.
    let out = env.run(None, &["--session", "0199", "done", shared]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(texts(&env, CX), ["Rename the CLI", "Review PR copy"]);
    assert_eq!(env.ledgers().len(), 1);
}

#[test]
fn a_session_s_own_shell_closes_only_its_own() {
    let env = workspace();
    let out = env
        .command(None, &env.work())
        .env("CLAUDE_CODE_SESSION_ID", CC)
        .args(["done", "rename", "pick"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        stderr(&out),
        "dogear: no dogear matches \"rename\"\ndogear: no dogear matches \"pick\"\n"
    );
    assert_eq!(texts(&env, CX), ["Rename the CLI"]);
    assert_eq!(env.ledgers().len(), 1);
}

#[test]
fn a_session_named_is_the_one_to_list_add_close_and_clear_in() {
    let env = workspace();
    for flag in [
        &["--session", "3f2a"][..],
        &["--session=3f2a9c1b"],
        &["--session", CC],
    ] {
        let out = env.run(None, &[flag, &["list"][..]].concat());
        assert_eq!(
            plain(&stdout(&out)),
            "1. Decide retry limit\n2. Review PR draft\n",
            "{flag:?}"
        );
    }
    let used = age(&env, CC, 18);
    assert_eq!(
        env.ok(None, &["--session", "3f2a", "add", "Handed over"]),
        "1. Decide retry limit\n2. Review PR draft\n3. Handed over\n"
    );
    assert!(
        fs::metadata(env.session_path(CC))
            .unwrap()
            .modified()
            .unwrap()
            > used
    );
    assert_eq!(
        env.ok(None, &["--session", "3f2a", "done", "1", "handed"]),
        "1. Review PR draft\n"
    );
    // Its file still says whose it is and where it ran.
    let file = env.session_file(CC).unwrap();
    assert_eq!(file["agent"], "claude-code");
    assert_eq!(
        file["workspace"],
        env.work()
            .canonicalize()
            .unwrap()
            .to_string_lossy()
            .as_ref()
    );
    assert_eq!(env.ok(None, &["--session", "3f2a", "clear"]), "");
    assert_eq!(env.session_file(CC), None);
    // The others are as they were.
    assert_eq!(texts(&env, CX), ["Rename the CLI"]);
    assert_eq!(env.ledgers().len(), 1);
}

#[test]
fn a_session_named_must_be_one_and_only_one() {
    let env = workspace();
    codex(&env, "0199bbbb-2222", &["add", "Another"]);
    let failed = |args: &[&str]| {
        let out = env.run(None, args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert_eq!(stdout(&out), "");
        stderr(&out)
    };
    assert_eq!(
        failed(&["--session", "nope", "list"]),
        "dogear: no session with dogears here starts with \"nope\"\n"
    );
    assert_eq!(
        failed(&["--session", "0199", "add", "Whose?"]),
        format!("dogear: \"0199\" matches 2 sessions: 0199bbbb-2222, {CX}\n")
    );
    // A whole id is never ambiguous, and names a session wherever it ran.
    codex(&env, "0199", &["add", "Short one"]);
    assert_eq!(
        env.ok(None, &["--session", "0199", "list"]),
        "1. Short one\n"
    );
    let other = env.dir.path().join("other");
    fs::create_dir_all(&other).unwrap();
    let run = |id: &str| {
        let out = env
            .command(None, &other)
            .args(["--session", id, "list"])
            .output()
            .unwrap();
        (out.status.code(), plain(&stdout(&out)))
    };
    assert_eq!(run(CX), (Some(0), "1. Rename the CLI\n".into()));
    assert_eq!(run("0199aaaa"), (Some(1), String::new()));
}

#[test]
fn a_session_named_that_a_tab_still_shows_keeps_its_tab_in_step() {
    let env = Env::new();
    env.session(CC, T3, &["add", "Alpha"]);
    env.ok(None, &["--session", "3f2a", "add", "Handed over"]);
    assert_eq!(env.label_texts("rig/t3"), ["Alpha", "Handed over"]);
    assert_eq!(env.mirror("rig/t3").unwrap()["session"], CC);
    // A tab that went to another session since is left alone.
    env.session("other", T3, &["add", "Other's"]);
    env.ok(None, &["--session", "3f2a", "done", "alpha"]);
    assert_eq!(texts(&env, CC), ["Handed over"]);
    assert_eq!(env.label_texts("rig/t3"), ["Other's"]);
}
