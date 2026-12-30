//! `dogear ui` as a person runs it: what it refuses without a terminal,
//! and, on a pseudo-terminal of its own, what each key does to the
//! ledgers, to Herdr's label and to stdout, and how it leaves the
//! terminal. What needs no terminal is tested in `src/ui.rs`.

mod common;

use common::Env;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

const T: Option<&str> = Some("t8k");
const CC: &str = "3f2a9c1b-0000-4000-8000-000000000001";
const CX: &str = "0199aaaa-1111-7000-8000-000000000002";

/// Runs a command on a pseudo-terminal, and prints all it drew there.
/// Its arguments: a file for the command's stdout, `-` for the terminal
/// itself, the steps as JSON, then the command. A step is `["wait",
/// "<text>"]`, for the text to be drawn since the last wait, in cells
/// that all change, as only those are drawn, `["send",
/// "<keys>"]`, or `["run", "<argv>"...]`, another command run meanwhile.
/// `sh` ends it with the exit code, and whether the terminal still edits
/// lines and echoes.
const DRIVER: &str = r#"
import fcntl, json, os, pty, select, struct, subprocess, sys, termios, time
out, steps, command = sys.argv[1], json.loads(sys.argv[2]), sys.argv[3:]
script = '''out=$1; shift
if [ "$out" = - ]; then "$@"; else "$@" >"$out"; fi
code=$?
case " $(stty -a | tr '\n;' '  ') " in
  *" -icanon "*|*" -echo "*) state=raw ;;
  *) state=cooked ;;
esac
echo "exit $code $state"'''
pid, fd = pty.fork()
if pid == 0:
    time.sleep(0.1)
    os.execvp("sh", ["sh", "-c", script, "sh", out] + command)
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
drawn, seen = b"", 0
def until(text):
    global drawn, seen
    end = time.time() + 10
    while text.encode() not in drawn[seen:]:
        left = end - time.time()
        if left <= 0 or not select.select([fd], [], [], left)[0]:
            sys.exit(f"never drew {text!r}: {drawn[-1500:]!r}")
        try:
            more = os.read(fd, 65536)
        except OSError:
            more = b""
        if not more:
            sys.exit(f"ended before {text!r}: {drawn[-1500:]!r}")
        drawn += more
    seen = drawn.index(text.encode(), seen) + len(text.encode())
for step in steps + [["wait", "exit "], ["wait", "\n"]]:
    if step[0] == "wait":
        until(step[1])
    elif step[0] == "send":
        os.write(fd, step[1].encode())
    else:
        subprocess.run(step[1:], check=True, stdout=subprocess.DEVNULL)
os.waitpid(pid, 0)
sys.stdout.buffer.write(drawn)
"#;

/// Two dogears of a Claude Code session, and one of a Codex session used
/// before it, as the dogears' own agents record them.
fn workspace(terminal: Option<&str>) -> Env {
    let env = Env::new();
    let codex = env
        .command(None, &env.work())
        .env("CODEX_THREAD_ID", CX)
        .args(["add", "Rename the CLI"])
        .output()
        .unwrap();
    assert!(codex.status.success());
    let used = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    let file = fs::File::options()
        .append(true)
        .open(env.session_path(CX))
        .unwrap();
    file.set_modified(used).unwrap();
    env.session(CC, terminal, &["add", "Decide retry limit", "-h é PR"]);
    env
}

/// Puts a command `name` on the PATH `drive` gives, which keeps what it
/// is told in `<name>.args` and what it is fed in `<name>.in`.
fn mock(env: &Env, name: &str, exit: u8) {
    let bin = env.dir.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let file = bin.join(name);
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >\"$0.args\"\ncat >\"$0.in\"\n[ {exit} = 0 ] || echo 'Error: no such block' >&2\nexit {exit}\n"
    );
    fs::write(&file, script).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
}

fn told(env: &Env, file: &str) -> String {
    fs::read_to_string(env.dir.path().join("bin").join(file)).unwrap()
}

/// What a run on a terminal came to.
struct Run {
    /// All it drew, escape sequences included.
    drawn: String,
    /// Its stdout, where that was a file.
    printed: String,
}

/// Runs `dogear <args>` on a terminal, taken through `steps`, with
/// stdout in a file when `piped`. It must leave the terminal as it was.
fn drive(env: &Env, terminal: Option<&str>, args: &[&str], steps: Value, piped: bool) -> Run {
    let out: PathBuf = env.dir.path().join("out");
    let path = format!(
        "{}:/usr/bin:/bin:/usr/sbin:/sbin",
        env.dir.path().join("bin").display()
    );
    let python = Command::new("sh")
        .args(["-c", "command -v python3"])
        .output()
        .unwrap();
    // The mocks alone are found, and `hc`'s `env python3`.
    let python = PathBuf::from(String::from_utf8(python.stdout).unwrap().trim());
    let path = format!("{path}:{}", python.parent().unwrap().display());
    let mut cmd = env.command(terminal, &env.work());
    let bin = cmd.get_program().to_os_string();
    let mut run = Command::new(&python);
    run.current_dir(env.work());
    for (name, value) in cmd.get_envs() {
        match value {
            Some(value) => run.env(name, value),
            None => run.env_remove(name),
        };
    }
    cmd.args(args);
    let done = run
        .env("PATH", path)
        .env("TERM", "xterm-256color")
        .env_remove("SSH_CONNECTION")
        .env_remove("SSH_TTY")
        .args(["-c", DRIVER])
        .arg(if piped { out.as_os_str() } else { "-".as_ref() })
        .arg(steps.to_string())
        .arg(bin)
        .args(args)
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    let drawn = String::from_utf8_lossy(&done.stdout).into_owned();
    assert!(drawn.ends_with("exit 0 cooked\r\n"), "{drawn:?}");
    let (up, down) = ("\x1b[?1049h", "\x1b[?1049l");
    assert_eq!(
        (drawn.matches(up).count(), drawn.matches(down).count()),
        (1, 1)
    );
    Run {
        drawn,
        printed: fs::read_to_string(out).unwrap_or_default(),
    }
}

fn texts(env: &Env, id: &str) -> Vec<String> {
    let dogears = env.session_file(id).map(|file| file["dogears"].clone());
    let dogears: Vec<Value> = dogears
        .and_then(|dogears| dogears.as_array().cloned())
        .unwrap_or_default();
    dogears
        .iter()
        .map(|entry| entry["t"].as_str().unwrap().to_string())
        .collect()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn run(env: &Env, args: &[&str]) -> Output {
    env.command(None, &env.work())
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

#[test]
fn help_names_it_and_flags_that_make_no_sense_are_refused() {
    let env = Env::new();
    for args in [&["--help"][..], &["ui", "--help"], &["pick", "--all", "-h"]] {
        let out = run(&env, args);
        assert_eq!(out.status.code(), Some(0));
        let help = text(&out.stdout);
        for part in [
            "ui [--all]",
            "dogear pick",
            "--rex-target <block>",
            "ui --print",
        ] {
            assert!(help.contains(part), "{part}: {help}");
        }
    }
    for args in [
        &["ui", "--nope"][..],
        &["pick", "--nope"],
        &["ui", "something"],
        &["ui", "--session"],
        &["ui", "--rex-target"],
        &["ui", "--print", "--rex-target", "b1"],
        &["--terminal", "t8k", "ui"],
    ] {
        let out = run(&env, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(text(&out.stderr).starts_with("Usage: dogear "));
        assert_eq!(text(&out.stdout), "");
    }
}

#[test]
fn without_a_terminal_or_a_session_that_is_there_it_says_so() {
    let env = workspace(None);
    let out = run(&env, &["ui", "--print"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(text(&out.stderr), "dogear: ui needs a terminal\n");
    assert_eq!(text(&out.stdout), "");
    for args in [&["ui", "--session", "nope"][..], &["--session=nope", "ui"]] {
        let out = run(&env, args);
        assert_eq!(out.status.code(), Some(1));
        assert!(text(&out.stderr).contains("no session with dogears here"));
    }
}

#[test]
fn print_gives_the_dogear_picked_alone_to_stdout() {
    let env = workspace(None);
    let steps = json!([
        ["wait", "quit"],
        ["send", "/cli"],
        ["wait", "clear"],
        ["send", "\r"]
    ]);
    let run = drive(&env, None, &["pick", "--print"], steps, true);
    assert_eq!(run.printed, "Rename the CLI\n");
    assert!(run.drawn.contains("claude-code · 3f2a9c1b"));

    // Nothing when none is picked.
    let steps = json!([["wait", "quit"], ["send", "q"]]);
    assert_eq!(
        drive(&env, None, &["ui", "--print"], steps, true).printed,
        ""
    );
}

#[test]
fn a_dismissal_reaches_the_session_s_herdr_label_and_undo_brings_both_back() {
    let env = workspace(T);
    // Both of the session's, so its file and label go.
    let steps = json!([
        ["wait", "quit"],
        ["send", "dd"],
        ["wait", "Dismissed"],
        ["send", "q"]
    ]);
    drive(&env, T, &["ui"], steps, false);
    assert_eq!((env.session_file(CC), env.label("t8k")), (None, None));
    assert_eq!(texts(&env, CX), ["Rename the CLI"]);

    let env = workspace(T);
    let then = env.session_file(CC).unwrap();
    let mirror = env.mirror("t8k");
    let steps = json!([
        ["wait", "quit"],
        ["send", "dd"],
        ["wait", "Dismissed"],
        ["send", "uu"],
        ["wait", "tored"],
        ["send", "\u{1b}"],
    ]);
    drive(&env, T, &["ui"], steps, false);
    let after = env.session_file(CC).unwrap();
    for field in ["session", "terminal", "workspace", "agent"] {
        assert_eq!(after[field], then[field], "{field}");
        assert!(after[field].is_string(), "{field}");
    }
    assert_eq!(texts(&env, CC), ["Decide retry limit", "-h é PR"]);
    assert_eq!(env.label_texts("t8k"), ["Decide retry limit", "-h é PR"]);
    let ids = |value: &Value| {
        let dogears = value["dogears"].as_array().unwrap().clone();
        dogears.iter().map(|e| e["id"].clone()).collect::<Vec<_>>()
    };
    assert_eq!(ids(&after), ids(&then));
    assert_eq!(env.mirror("t8k"), mirror);
}

#[test]
fn undo_leaves_alone_a_label_that_went_to_another_session() {
    let env = workspace(T);
    let bin = env!("CARGO_BIN_EXE_dogear");
    let other = format!("CLAUDE_CODE_SESSION_ID=other {bin} add 'Of another'");
    let steps = json!([
        ["wait", "quit"],
        ["send", "dd"],
        ["wait", "Dismissed"],
        ["wait", "odex"],
        ["run", "sh", "-c", other],
        ["send", "u"],
        ["wait", "tored"],
        ["send", "q"],
    ]);
    drive(&env, T, &["ui"], steps, false);
    assert_eq!(env.label_texts("t8k"), ["Of another"]);
    assert_eq!(env.mirror("t8k").unwrap()["session"], "other");
    assert_eq!(texts(&env, CC), ["-h é PR"]);
}

#[test]
fn a_dogear_added_or_closed_elsewhere_shows_while_it_is_open() {
    let env = workspace(None);
    let bin = env!("CARGO_BIN_EXE_dogear");
    let steps = json!([
        ["wait", "quit"],
        ["run", bin, "--session", CX, "add", "Zebra"],
        ["wait", "Zebra"],
        ["run", bin, "--session", CX, "done", "Zebra", "Rename"],
        ["run", bin, "--session", CC, "done", "Decide", "PR"],
        ["wait", "work."],
        ["send", "\u{3}"],
    ]);
    drive(&env, None, &["ui"], steps, false);
}

#[test]
fn enter_copies_and_stays() {
    let env = workspace(None);
    for name in ["pbcopy", "wl-copy"] {
        mock(&env, name, 0);
    }
    let steps = json!([
        ["wait", "quit"],
        ["send", "j\r"],
        ["wait", "Copied"],
        ["send", "q"],
    ]);
    let run = drive(&env, None, &["ui"], steps, false);
    let tool = if cfg!(target_os = "macos") {
        "pbcopy"
    } else {
        "wl-copy"
    };
    assert_eq!(told(&env, &format!("{tool}.in")), "-h é PR");
    assert!(!run.drawn.contains("\x1b]52;"));

    // Through the terminal where no tool takes it.
    for name in ["pbcopy", "wl-copy", "xclip", "xsel"] {
        mock(&env, name, 1);
    }
    let steps = json!([
        ["wait", "quit"],
        ["send", "\r"],
        ["wait", "Copied"],
        ["send", "q"]
    ]);
    let run = drive(&env, None, &["ui"], steps, false);
    assert!(run.drawn.contains("\x1b]52;c;RGVjaWRlIHJldHJ5IGxpbWl0\x07"));
}

#[test]
fn a_rex_target_gets_the_dogear_with_no_enter_and_a_failure_shows() {
    let env = workspace(None);
    mock(&env, "rex", 0);
    let steps = json!([["wait", "paste"], ["send", "j\r"]]);
    drive(
        &env,
        None,
        &["ui", "--rex-target", "block:b1"],
        steps,
        false,
    );
    assert_eq!(told(&env, "rex.args"), "send\n-b\nblock:b1\n--\n-h é PR\n");
    assert_eq!(told(&env, "rex.in"), "");

    mock(&env, "rex", 3);
    let steps = json!([
        ["wait", "paste"],
        ["send", "\r"],
        ["wait", "block"],
        ["send", "q"]
    ]);
    let run = drive(&env, None, &["ui", "--rex-target=b1"], steps, false);
    assert!(run.drawn.contains("rex:"));
}

#[test]
fn it_shows_one_session_s_or_every_workspace_s_when_asked() {
    let env = workspace(None);
    let other = env.dir.path().join("other");
    fs::create_dir_all(other.join(".git")).unwrap();
    let added = env
        .command(None, &other)
        .args(["add", "Elsewhere"])
        .output()
        .unwrap();
    assert!(added.status.success());

    let quit = || json!([["wait", "quit"], ["send", "q"]]);
    let run = drive(&env, None, &["ui"], quit(), false);
    assert!(run.drawn.contains("Rename") && !run.drawn.contains("Elsewhere"));
    let run = drive(&env, None, &["ui", "--all"], quit(), false);
    for part in [
        "workspaces",
        "Rename",
        "Elsewhere",
        "0199aaaa · work",
        "workspace · other",
    ] {
        assert!(run.drawn.contains(part), "{part}: {:?}", run.drawn);
    }
    for args in [
        &["ui", "--session", "0199"][..],
        &["--session", "0199", "ui"],
    ] {
        let run = drive(&env, None, args, quit(), false);
        assert!(run.drawn.contains("Rename") && !run.drawn.contains("Decide"));
    }
}
