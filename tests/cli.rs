//! The prototype's `test_dogear.sh`, case by case, then what the prototype
//! never had: a bare `dogear`, the workspace's own ledger outside Herdr,
//! and each dogear's id and age. No run here is an agent session's;
//! `session.rs` has those, and `workspace.rs` what a person sees of them.

mod common;

use common::{Env, texts};
use serde_json::Value;
use std::fs;

const T: Option<&str> = Some("t8k");

fn stdout(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// The dogears `list --json` prints in `terminal`.
fn listed(env: &Env, terminal: Option<&str>) -> Vec<Value> {
    serde_json::from_str(&env.ok(terminal, &["list", "--json"])).unwrap()
}

#[test]
fn outside_herdr_without_a_terminal_it_keeps_the_workspace_s_ledger() {
    let env = Env::new();
    assert_eq!(env.ok(None, &["list"]), "");
    assert_eq!(env.ok(None, &[]), "");
    env.ok(None, &["add", "Pick a name"]);
    assert_eq!(env.ok(None, &[]), "1. Pick a name\n");
    assert_eq!(env.ledgers().len(), 1);
}

#[test]
fn an_empty_ledger_prints_nothing_or_an_empty_array() {
    let env = Env::new();
    assert_eq!(env.ok(T, &["list"]), "");
    assert_eq!(env.ok(T, &["list", "--json"]), "[]\n");
}

#[test]
fn add_keeps_quotes_equals_and_unicode_joins_lines_and_skips_duplicates() {
    let env = Env::new();
    env.ok(T, &["add", "Download Hans's homework?"]);
    env.ok(
        T,
        &[
            "add",
            r#"Positioning: tier=paid, "pro", Raphaëlstraat #1265"#,
        ],
    );
    env.ok(T, &["add", "download hans's homework?"]);
    let printed = env.ok(T, &["add", "Line one\n  line two  "]);
    let expected = [
        "Download Hans's homework?",
        r#"Positioning: tier=paid, "pro", Raphaëlstraat #1265"#,
        "Line one line two",
    ];
    assert_eq!(texts(&env.ok(T, &["list", "--json"])), expected);
    let list = env.ok(T, &["list"]);
    assert_eq!(list, printed);
    assert_eq!(
        list,
        format!(
            "1. {}\n2. {}\n3. {}\n",
            expected[0], expected[1], expected[2]
        )
    );
}

#[test]
fn each_dogear_has_an_id_and_its_age_and_json_says_the_same() {
    let env = Env::new();
    env.set_label(
        "t8k",
        r#"["Old one", {"t":"Timed","at":1700}, {"id":"a3f1","t":"Named","at":1800}]"#,
    );
    let printed = stdout(&env.run(T, &["add", "New one"]));
    let dogears = listed(&env, T);
    assert_eq!(dogears.len(), 4);
    let ids: Vec<&str> = dogears.iter().map(|e| e["id"].as_str().unwrap()).collect();
    for id in &ids {
        assert!(
            id.len() == 4 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "{id}"
        );
        // None reads as a number in the list.
        assert!(id.bytes().any(|b| b.is_ascii_lowercase()), "{id}");
    }
    assert_eq!(ids[2], "a3f1");
    assert_eq!(
        ids.iter().collect::<std::collections::HashSet<_>>().len(),
        4
    );
    // One from before dogears had ids has no time, and stays so.
    assert_eq!(
        dogears[0],
        serde_json::json!({ "id": ids[0], "t": "Old one" })
    );
    assert_eq!(
        dogears[1],
        serde_json::json!({ "id": ids[1], "t": "Timed", "at": 1700 })
    );
    assert!(dogears[3]["at"].is_u64());
    // The list has each on a line: number, id, text, age where known.
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines[0], format!("1. [{}] Old one", ids[0]));
    assert_eq!(lines[3], format!("4. [{}] New one (now)", ids[3]));
    let (timed, age) = lines[1].rsplit_once(" (").unwrap();
    assert_eq!(timed, format!("2. [{}] Timed", ids[1]));
    assert!(
        age.ends_with("d)") && age[..age.len() - 2].parse::<u64>().is_ok(),
        "{age}"
    );
    assert_eq!(stdout(&env.run(T, &["list"])), printed);
    // The label holds the same, for Herdr's mod to read as before.
    let label: Value = serde_json::from_str(&env.label("t8k").unwrap()).unwrap();
    assert_eq!(label, Value::Array(dogears.clone()));
    // An id is the same wherever its text is read from.
    env.set_label("rig/t3", r#"["new ONE"]"#);
    assert_eq!(listed(&env, Some("rig/t3"))[0]["id"], ids[3]);
}

#[test]
fn done_closes_by_id_whatever_its_case() {
    let env = Env::new();
    env.ok(T, &["add", "Pick a name", "Ship it"]);
    let id = listed(&env, T)[0]["id"].as_str().unwrap().to_uppercase();
    assert_eq!(env.ok(T, &["done", &id]), "1. Ship it\n");
    // Gone, the id matches nothing.
    let out = env.run(T, &["done", &id]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(stderr(&out), format!("dogear: no dogear matches {id:?}\n"));
}

#[test]
fn done_closes_none_of_several_dogears_that_text_is_found_in() {
    let env = Env::new();
    env.ok(
        T,
        &[
            "add",
            "Review PR draft",
            "Review PR copy",
            "Ship it",
            "Review",
        ],
    );
    let ids: Vec<String> = listed(&env, T)
        .iter()
        .map(|e| e["id"].as_str().unwrap().to_string())
        .collect();
    // "pr" is found in two, so neither closes; "ship" in one, which does.
    let out = env.run(T, &["done", "PR", "ship"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stdout(&out),
        format!(
            "1. [{}] Review PR draft (now)\n2. [{}] Review PR copy (now)\n3. [{}] Review (now)\n",
            ids[0], ids[1], ids[3]
        )
    );
    assert_eq!(
        stderr(&out),
        format!(
            "dogear: \"PR\" matches 2 dogears, so none was closed; say which by its id:\n  [{}] Review PR draft (now)\n  [{}] Review PR copy (now)\n",
            ids[0], ids[1]
        )
    );
    assert_eq!(
        env.label_texts("t8k"),
        ["Review PR draft", "Review PR copy", "Review"]
    );
    // A dogear's whole text means that dogear, though others contain it.
    assert_eq!(
        env.ok(T, &["done", "review"]),
        "1. Review PR draft\n2. Review PR copy\n"
    );
    // And an id says which of the rest.
    assert_eq!(env.ok(T, &["done", &ids[1]]), "1. Review PR draft\n");
}

#[test]
fn done_by_number_then_by_text_whatever_its_case_and_the_last_removes_the_label() {
    let env = Env::new();
    env.ok(
        T,
        &[
            "add",
            "Download Hans's homework?",
            "Positioning: Raphaëlstraat",
            "Line one",
        ],
    );
    env.ok(T, &["done", "1"]);
    let left = texts(&env.ok(T, &["list", "--json"]));
    assert_eq!(left.len(), 2);
    assert!(left[0].starts_with("Positioning:"));

    assert_eq!(env.ok(T, &["done", "raphaëlstraat"]), "1. Line one\n");
    assert_eq!(texts(&env.ok(T, &["list", "--json"])), ["Line one"]);

    env.ok(T, &["done", "1"]);
    assert_eq!(env.label("t8k"), None);
    assert_eq!(env.state()["t8k"]["herdr.space"], "sp1");
}

#[test]
fn done_names_what_matched_nothing_and_still_prints_the_ledger() {
    let env = Env::new();
    env.ok(T, &["add", "Pick a name", "Ship it"]);
    // One closed already, a number out of range, and one that closes.
    let out = env.run(T, &["done", "Call Hans", "7", "ship"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(common::plain(&stdout(&out)), "1. Pick a name\n");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "dogear: no dogear matches \"Call Hans\"\ndogear: no dogear matches \"7\"\n"
    );
    assert_eq!(env.label_texts("t8k"), ["Pick a name"]);

    // A match says nothing more than the ledger.
    let out = env.run(T, &["done", "1"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty() && out.stderr.is_empty());
}

#[test]
fn a_corrupt_label_reads_as_empty_and_starts_over() {
    let env = Env::new();
    env.set_label("t8k", "{not-valid-json");
    assert_eq!(env.ok(T, &["list"]), "");
    env.ok(T, &["add", "Fresh item"]);
    assert_eq!(texts(&env.ok(T, &["list", "--json"])), ["Fresh item"]);
}

#[test]
fn terminal_flag_names_another_terminal_and_clear_removes_the_label() {
    let env = Env::new();
    env.ok(T, &["add", "Local dogear"]);
    env.ok(T, &["--terminal", "rig/t3", "add", "Remote dogear"]);
    assert_eq!(
        texts(&env.ok(T, &["--terminal=rig/t3", "list", "--json"])),
        ["Remote dogear"]
    );
    assert_eq!(
        env.ok(None, &["--terminal", "rig/t3", "list"]),
        "1. Remote dogear\n"
    );
    env.ok(T, &["clear"]);
    assert_eq!(env.label("t8k"), None);
    let remote: Value = serde_json::from_str(&env.label("rig/t3").unwrap()).unwrap();
    assert_eq!(remote[0]["t"], "Remote dogear");
    assert!(remote[0]["at"].is_u64());
}

#[test]
fn hc_failures_pass_on_its_error_and_exit_code() {
    let env = Env::new();
    let out = env.run(Some("gone"), &["list"]);
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "error: no terminal \"gone\"\n"
    );
}

#[test]
fn legacy_plain_strings_keep_their_place_and_gain_no_time() {
    let env = Env::new();
    env.set_label("t8k", r#"["Old one"]"#);
    env.ok(T, &["add", "New one"]);
    let label: Value = serde_json::from_str(&env.label("t8k").unwrap()).unwrap();
    assert_eq!(label[0]["t"], "Old one");
    assert_eq!(label[0].get("at"), None);
    assert_eq!(label[1]["t"], "New one");
}

#[test]
fn usage_errors_exit_2() {
    let env = Env::new();
    for args in [
        &["add"][..],
        &["done"],
        &["nonsense"],
        &["--terminal"],
        &["--session"],
        &["--terminal", "t8k", "--session", "s1", "list"],
        &["--session", "s1", "mcp"],
        &["--workspace", "list"],
        &["doctor", "now"],
        &["instructions", "now"],
        &["status", "--nope"],
        &["status", "--color=loud"],
        &["status", "--session"],
    ] {
        let out = env.run(T, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(String::from_utf8_lossy(&out.stderr).starts_with("Usage: dogear"));
    }
}

#[test]
fn help_describes_each_command() {
    let env = Env::new();
    for flag in ["-h", "--help"] {
        let out = env.run(T, &[flag]);
        assert_eq!(out.status.code(), Some(0), "{flag}");
        assert!(out.stderr.is_empty(), "{flag}");
        let help = String::from_utf8_lossy(&out.stdout);
        assert!(help.starts_with("Usage: dogear"), "{help}");
        for command in [
            "list [--json]",
            "add <text>...",
            "done <idx-id-or-match>...",
            "clear",
            "adopt <id-prefix>",
            "status [--json]",
            "instructions",
            "doctor",
            "mcp",
            "setup",
            "upgrade",
            "upgrade --check",
            "herdr install",
            "herdr uninstall",
            "--terminal <id>",
            "--session <id-prefix>",
        ] {
            let line = help
                .lines()
                .find(|line| line.trim_start().starts_with(command))
                .unwrap_or_else(|| panic!("no {command} in {help}"));
            assert!(line.len() > command.len() + 4, "{line}");
        }
    }
    assert_eq!(env.label("t8k"), None);
}

#[test]
fn a_bare_dogear_lists() {
    let env = Env::new();
    env.ok(T, &["add", "One"]);
    assert_eq!(env.ok(T, &[]), "1. One\n");
}

#[test]
fn the_workspace_ledger_is_kept_locally_and_shared_across_its_folders() {
    let env = Env::new();
    assert_eq!(env.ok(None, &["list"]), "");
    env.ok(None, &["add", "Pick a name"]);
    let sub = env
        .command(None, &env.work().join("sub"))
        .args(["list"])
        .output()
        .unwrap();
    assert_eq!(common::plain(&stdout(&sub)), "1. Pick a name\n");

    let ledgers = env.ledgers();
    assert_eq!(ledgers.len(), 1);
    let file: Value = serde_json::from_str(&fs::read_to_string(&ledgers[0]).unwrap()).unwrap();
    let work = env.work().canonicalize().unwrap();
    assert_eq!(file["workspace"], work.to_string_lossy().as_ref());
    assert_eq!(file["dogears"][0]["t"], "Pick a name");
    assert!(file["dogears"][0]["at"].is_u64());
    // Herdr's terminal is untouched.
    assert_eq!(env.label("t8k"), None);
}

#[test]
fn inside_herdr_the_terminal_s_label_is_the_ledger_and_no_file_is_kept() {
    let env = Env::new();
    env.ok(T, &["add", "On the label"]);
    assert_eq!(env.label_texts("t8k"), ["On the label"]);
    assert!(!env.state_dir().exists());
    assert_eq!(env.ok(None, &["list"]), "");
}

#[test]
fn the_workspace_ledger_goes_once_empty_and_recovers_from_corruption() {
    let env = Env::new();
    env.ok(None, &["add", "One", "Two"]);
    env.ok(None, &["done", "one"]);
    assert_eq!(texts(&env.ok(None, &["list", "--json"])), ["Two"]);
    env.ok(None, &["clear"]);
    assert!(env.ledgers().is_empty());

    env.ok(None, &["add", "Three"]);
    fs::write(&env.ledgers()[0], "{not-valid-json").unwrap();
    assert_eq!(env.ok(None, &["list"]), "");
    env.ok(None, &["add", "Four"]);
    assert_eq!(env.ok(None, &["list"]), "1. Four\n");
}

#[test]
fn other_workspaces_keep_their_own() {
    let env = Env::new();
    let other = env.dir.path().join("other");
    fs::create_dir_all(&other).unwrap();
    env.ok(None, &["add", "Here"]);
    let out = env.command(None, &other).args(["list"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "");
}

#[test]
fn nothing_open_says_so_to_a_person_and_nothing_to_a_pipe() {
    let env = Env::new();
    for terminal in [None, T] {
        assert_eq!(env.ok(terminal, &["list"]), "");
        assert_eq!(env.ok(terminal, &[]), "");
        // In a terminal of its own, as a person runs it.
        let out = env
            .command(terminal, &env.work())
            .env("DOGEAR", env!("CARGO_BIN_EXE_dogear"))
            .output_in_a_terminal();
        assert_eq!(out, "No dogears.\r\n", "{terminal:?}");
    }
    assert_eq!(env.ok(None, &["list", "--json"]), "[]\n");
}

/// A command with a terminal for its stdout.
trait InATerminal {
    fn output_in_a_terminal(&mut self) -> String;
}

impl InATerminal for std::process::Command {
    /// What `dogear`, named in `DOGEAR`, prints with this command's
    /// settings and a terminal for its stdout.
    fn output_in_a_terminal(&mut self) -> String {
        // The terminal stays open here until what was printed is read.
        let script = "
import os, pty, select, subprocess, sys
ours, theirs = pty.openpty()
subprocess.run([os.environ['DOGEAR']], stdin=subprocess.DEVNULL, stdout=theirs, timeout=30)
while select.select([ours], [], [], 0.2)[0]:
    sys.stdout.buffer.write(os.read(ours, 1024))
";
        let mut python = std::process::Command::new("python3");
        python.args(["-c", script]).env_clear();
        python.envs(self.get_envs().filter_map(|(k, v)| Some((k, v?))));
        python.env("PATH", "/usr/bin:/bin");
        if let Some(dir) = self.get_current_dir() {
            python.current_dir(dir);
        }
        let out = python.stdin(std::process::Stdio::null()).output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        stdout(&out)
    }
}

#[test]
fn version_flags_print_the_version() {
    let env = Env::new();
    for flag in ["-V", "--version"] {
        let expected = format!("dogear {}\n", env!("CARGO_PKG_VERSION"));
        assert_eq!(env.ok(None, &[flag]), expected);
    }
}
