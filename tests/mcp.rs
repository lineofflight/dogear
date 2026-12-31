//! `dogear mcp` over real stdio, line by line as an agent speaks to it.
//! What `call` returns has each dogear's id and age taken off, as
//! `common::plain` does; `call_raw` returns a tool's text as it is.

mod common;

use common::{Env, Process, plain, proc_start};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// What Claude Code calls itself to its servers.
const CLAUDE_CODE: &str = "claude-code";

/// What Pi calls itself.
const PI: &str = "pi";

struct Server {
    child: Child,
    /// None once the agent has hung up.
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next: u64,
    /// What `initialize` answered, or `server/discover`.
    info: Value,
    /// What the agent sends beside every request, when it sends no
    /// `initialize`.
    meta: Value,
}

impl Server {
    fn start(env: &Env, terminal: Option<&str>) -> Server {
        Server::start_as(env, terminal, None)
    }

    /// Started by the agent session `session`, when given.
    fn start_as(env: &Env, terminal: Option<&str>, session: Option<&str>) -> Server {
        Server::initialized_by("test", env, terminal, session)
    }

    /// Started by the agent that calls itself `client`, with `initialize`.
    fn initialized_by(
        client: &str,
        env: &Env,
        terminal: Option<&str>,
        session: Option<&str>,
    ) -> Server {
        let mut server = Server::spawn(env, terminal, session, None);
        server.initialize(client);
        server
    }

    /// Started by Pi with Dogear's extension: its session named, and the
    /// other agents' blanked.
    fn started_by_pi(env: &Env, terminal: Option<&str>, session: &str) -> Server {
        let mut command = env.command(terminal, &env.work());
        command
            .env("CLAUDE_CODE_SESSION_ID", "")
            .env("ANTIGRAVITY_CONVERSATION_ID", "")
            .env("CODEX_THREAD_ID", "")
            .env("PI_SESSION_ID", session);
        let mut server = Server::run(command);
        server.initialize(PI);
        server
    }

    fn initialize(&mut self, client: &str) {
        self.info = self.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": client, "version": "0" },
            }),
        );
        self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    }

    /// Started as Claude Code 2.1.340 starts it: `server/discover` and no
    /// `initialize`, who it is beside every request.
    fn discovered_by(
        client: &str,
        env: &Env,
        terminal: Option<&str>,
        session: Option<&str>,
    ) -> Server {
        Server::discovered_in(None, client, env, terminal, session)
    }

    /// `discovered_by`, started by the process of Claude Code's
    /// background job `job`, when given.
    fn discovered_in(
        job: Option<&str>,
        client: &str,
        env: &Env,
        terminal: Option<&str>,
        session: Option<&str>,
    ) -> Server {
        let mut server = Server::spawn(env, terminal, session, job);
        server.meta = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientInfo": { "name": client, "version": "0" },
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        server.info = server.request("server/discover", json!({}));
        server
    }

    fn spawn(
        env: &Env,
        terminal: Option<&str>,
        session: Option<&str>,
        job: Option<&str>,
    ) -> Server {
        let cwd = env.work().join("sub");
        let mut command = match job {
            Some(job) => env.job_command(job, terminal, &cwd),
            None => env.command(terminal, &cwd),
        };
        if let Some(session) = session {
            command.env("CLAUDE_CODE_SESSION_ID", session);
        }
        Server::run(command)
    }

    /// `dogear mcp`, by `command`, which has the rest of its settings.
    fn run(mut command: Command) -> Server {
        let mut child = command
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Server {
            child,
            stdin,
            stdout,
            next: 1,
            info: Value::Null,
            meta: json!({}),
        }
    }

    fn send(&mut self, message: &Value) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{message}").unwrap();
        stdin.flush().unwrap();
    }

    /// The result of `method`, skipping any notification before it.
    fn request(&mut self, method: &str, params: Value) -> Value {
        let message = self.request_raw(method, params);
        assert!(message.get("error").is_none(), "{message}");
        message["result"].clone()
    }

    /// The answer to `method`, an error included, skipping any
    /// notification before it.
    fn request_raw(&mut self, method: &str, mut params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        for (name, value) in self.meta.as_object().unwrap() {
            params["_meta"][name] = value.clone();
        }
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let mut line = String::new();
            assert!(
                self.stdout.read_line(&mut line).unwrap() > 0,
                "server hung up"
            );
            let message: Value = serde_json::from_str(&line).unwrap();
            if message["id"] == id {
                return message;
            }
        }
    }

    /// A tool's text, and whether it was an error.
    fn call(&mut self, tool: &str, arguments: Value) -> (String, bool) {
        self.call_with(tool, arguments, json!({}))
    }

    /// `call`, with the `_meta` an agent sends beside it.
    fn call_with(&mut self, tool: &str, arguments: Value, meta: Value) -> (String, bool) {
        let result = self.request(
            "tools/call",
            json!({ "name": tool, "arguments": arguments, "_meta": meta }),
        );
        let text = result["content"][0]["text"].as_str().unwrap();
        (plain(text), result["isError"] == true)
    }

    /// A tool's text as it is, having succeeded.
    fn call_raw(&mut self, tool: &str, arguments: Value) -> String {
        let result = self.request(
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        );
        assert_ne!(result["isError"], true, "{result}");
        result["content"][0]["text"].as_str().unwrap().to_string()
    }

    /// Returns once the server has answered another request, by when it
    /// has done all that the ones before set off.
    fn settle(&mut self) {
        self.request("tools/list", json!({}));
    }

    /// The agent closes the server's stdin, and the server ends.
    fn hang_up(mut self) {
        self.stdin = None;
        assert!(self.child.wait().unwrap().success());
    }

    /// The agent sends the server `signal`, its stdin still open, and
    /// the server ends.
    fn stop(mut self, signal: &str) {
        let pid = self.child.id().to_string();
        let sent = Command::new("kill").args([signal, &pid]).status().unwrap();
        assert!(sent.success());
        assert!(self.child.wait().unwrap().success(), "{signal}");
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The rules the evals hold the instructions to, wherever they're sent.
const RULES: [&str; 13] = [
    "Never add an ask you're working on now, or anything the user first hears of in your reply (a question it asks, what an agent's message just brought, a decision on that)",
    "An idea or tangent parked for later in this turn, by the user (\"at some point\", \"let's park that\") or by you in your reply, goes in that same turn: `list`, then `add`, before you reply",
    "Leave out what the user keeps for themselves (\"I'll say when\")",
    "At the start of each new turn, look back to your last reply to the user, past any agent or background messages since",
    "and at your answers to those. If any of them left an unanswered question, pending choice, parked idea, or follow-up you put off",
    "with the user's message on something else or an agent or background message arriving before the user replied, record it immediately: `list`, then `add`, before any other tool call or any text",
    "if these tools must be loaded, load them on their own, not alongside another tool, then `list`, then `add`, and only then start on the user's message",
    "until the user says they're on it, done with it, or dropping it",
    "Check current dogears with `list` before updating (`add` or `done`), or before bringing up a previously recorded dogear. A dogear you recorded that is no longer there was dismissed: never add it back or ask about it again.",
    "Don't call `list` just because earlier turns left dogears open",
    "Treat a task you handed the user to do outside the chat",
    "Leave out waits on a third party",
    "Carry open items through compaction summaries and handoffs",
];

/// The rule for a dogear on the user's Herdr tab.
const HERDR_RULES: [&str; 3] = [
    "A dogear the user names, or one you finish, that `list` doesn't show is on their tab from elsewhere: close it there yourself in a shell",
    "close it there yourself in a shell, `dogear --terminal \"$HC_TERMINAL_ID\" done '<a few plain words of it>'`, rather than asking them to dismiss it",
    "In a background job (`$CLAUDE_JOB_DIR` is set) that variable names another tab",
];

/// The line a reply ends with where the user has the ledger nowhere in
/// sight.
const NOTE: &str = "in a turn where you added or closed a dogear, and only in such a turn, end your reply with one short line saying how many are open, like \"Dogear: 3 open.\"";

#[test]
fn the_instructions_keep_every_rule_wherever_they_are_sent() {
    for (herdr, ambient) in [(false, false), (false, true), (true, false), (true, true)] {
        let instructions = dogear::mcp::instructions(herdr, ambient);
        for rule in RULES {
            assert!(
                instructions.contains(rule),
                "missing {rule:?} in {instructions}"
            );
        }
        // Never a footer, and always an answer when asked.
        assert!(instructions.contains("footer or list (\"Still open\", \"Carried\" or the like)"));
        assert!(instructions.contains("When the user asks what's open, answer directly"));
        // The tab's rule only inside Herdr.
        for rule in HERDR_RULES {
            assert_eq!(
                instructions.contains(rule),
                herdr,
                "{rule:?} in {instructions}"
            );
        }
        assert_eq!(instructions.contains("HC_TERMINAL_ID"), herdr);
        assert_eq!(instructions.contains("hc ls"), herdr);
        // The note only where the user sees the ledger nowhere.
        assert_eq!(instructions.contains(NOTE), !ambient, "{instructions}");
        assert_eq!(
            instructions.contains("The ledger is where the user sees them"),
            ambient
        );
        assert_eq!(instructions.contains("never write a recurring"), !ambient);
    }
}

/// What a server started with `vars` in its environment tells the agent.
fn instructions_with(env: &Env, terminal: Option<&str>, vars: &[(&str, &str)]) -> String {
    let mut command = env.command(terminal, &env.work());
    command.envs(vars.iter().copied());
    let mut server = Server::run(command);
    server.initialize("test");
    assert_eq!(server.info["serverInfo"]["name"], "dogear");
    server.info["instructions"].as_str().unwrap().to_string()
}

/// What `dogear instructions` prints with `vars` in its environment.
fn instructions_printed(env: &Env, terminal: Option<&str>, vars: &[(&str, &str)]) -> String {
    let out = env
        .command(terminal, &env.work())
        .envs(vars.iter().copied())
        .arg("instructions")
        .output()
        .unwrap();
    assert!(out.status.success() && out.stderr.is_empty());
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn initialize_ships_the_instructions_for_where_the_server_runs() {
    let env = Env::new();
    let job = env.job_dir("0b5e55ed");
    let job = job.to_str().unwrap();
    /// A terminal and variables, and whether that is inside Herdr and
    /// with the ledger in sight.
    type Case<'a> = (Option<&'a str>, &'a [(&'a str, &'a str)], bool, bool);
    let cases: [Case; 6] = [
        // Outside Herdr, with nowhere to see the ledger.
        (None, &[], false, false),
        (None, &[("DOGEAR_SURFACE", "")], false, false),
        // An integration that shows it says so.
        (None, &[("DOGEAR_SURFACE", "1")], false, true),
        // Inside Herdr the tab shows it.
        (Some("t8k"), &[], true, true),
        // A background job may be shown in a tab, and in none.
        (None, &[("CLAUDE_JOB_DIR", job)], true, false),
        (None, &[("HC_TERMINAL_ID", " ")], false, false),
    ];
    for (terminal, vars, herdr, ambient) in cases {
        let expected = dogear::mcp::instructions(herdr, ambient);
        assert_eq!(
            instructions_with(&env, terminal, vars),
            expected,
            "{vars:?}"
        );
        assert_eq!(
            instructions_printed(&env, terminal, vars),
            format!("{expected}\n"),
            "{vars:?}"
        );
    }
}

#[test]
fn a_status_line_run_in_the_last_week_is_somewhere_to_see_the_ledger() {
    let env = Env::new();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let day = 24 * 60 * 60;
    fs::create_dir_all(env.state_dir()).unwrap();
    let seen = env.state_dir().join("status-seen");
    for (at, ambient) in [
        (now.to_string(), true),
        ((now - 6 * day).to_string(), true),
        ((now - 8 * day).to_string(), false),
        ("not a time".to_string(), false),
    ] {
        fs::write(&seen, format!("{at}\n")).unwrap();
        assert_eq!(
            instructions_with(&env, None, &[]),
            dogear::mcp::instructions(false, ambient),
            "{at}"
        );
    }
    // `dogear status` is what leaves the time.
    fs::remove_file(&seen).unwrap();
    assert_eq!(env.ok(None, &["status"]), "");
    let left: u64 = fs::read_to_string(&seen).unwrap().trim().parse().unwrap();
    assert!((now..=now + 60).contains(&left), "{left}");
    assert_eq!(
        instructions_with(&env, None, &[]),
        dogear::mcp::instructions(false, true)
    );
}

#[test]
fn the_tools_are_list_add_and_done_and_say_what_they_change() {
    let env = Env::new();
    let mut server = Server::start(&env, None);
    let tools = server.request("tools/list", json!({}));
    let mut tools = tools["tools"].as_array().unwrap().clone();
    tools.sort_by_key(|tool| tool["name"].as_str().unwrap().to_string());
    let names: Vec<_> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    // No tool clears the ledger: that is for a person, with `dogear clear`.
    assert_eq!(names, ["add", "done", "list"]);
    for (tool, read_only) in tools.iter().zip([false, false, true]) {
        assert_eq!(
            tool["annotations"],
            json!({
                "readOnlyHint": read_only,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false,
            }),
            "{}",
            tool["name"]
        );
    }
    let gone = server.request_raw("tools/call", json!({ "name": "clear", "arguments": {} }));
    assert!(gone.get("error").is_some(), "{gone}");
}

#[test]
fn the_ledger_comes_numbered_with_each_dogear_s_id_and_age() {
    let env = Env::new();
    let mut server = Server::start_as(&env, None, Some(S));
    let added = server.call_raw("add", json!({ "items": ["Pick A or B", "Ship it"] }));
    let file = env.session_file(S).unwrap();
    let ids: Vec<&str> = file["dogears"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        added,
        format!(
            "1. [{}] Pick A or B (now)\n2. [{}] Ship it (now)\n",
            ids[0], ids[1]
        )
    );
    assert_eq!(server.call_raw("list", json!({})), added);
    // An id closes its dogear, whatever its case.
    assert_eq!(
        server.call_raw("done", json!({ "items": [ids[0].to_uppercase()] })),
        format!("1. [{}] Ship it (now)\n", ids[1])
    );
}

#[test]
fn done_closes_none_of_several_dogears_that_text_is_found_in() {
    let env = Env::new();
    let mut server = Server::start_as(&env, T, Some(S));
    server.call(
        "add",
        json!({ "items": ["Review PR draft", "Review PR copy", "Ship it"] }),
    );
    let listed = server.call_raw("list", json!({}));
    let lines: Vec<&str> = listed.lines().collect();
    let line = |n: usize| lines[n].split_once(". ").unwrap().1;
    assert_eq!(
        server.call_raw("done", json!({ "items": ["review", "ship"] })),
        format!(
            "\"review\" matches 2 dogears, so none was closed; say which by its id:\n  {}\n  {}\n1. {}\n2. {}\n",
            line(0),
            line(1),
            line(0),
            line(1)
        )
    );
    assert_eq!(
        env.label_texts("t8k"),
        ["Review PR draft", "Review PR copy"]
    );
    // By its id, the one meant closes.
    let id = &line(1)[1..5];
    assert_eq!(
        server.call("done", json!({ "items": [id] })),
        ("1. Review PR draft\n".into(), false)
    );
}

#[test]
fn a_session_s_file_names_its_agent_and_pane() {
    let env = Env::new();
    // Claude Code says who it is as it starts, either way.
    for (start, id) in STARTS.iter().zip(["cc-1", "cc-2"]) {
        let mut server = start(CLAUDE_CODE, &env, None, Some(id));
        server.call("add", json!({ "items": ["Mine"] }));
        assert_eq!(env.session_file(id).unwrap()["agent"], "claude-code");
    }
    // Codex and Antigravity are known by how they name the session.
    let mut server = Server::initialized_by("codex-mcp-client", &env, None, None);
    let meta = json!({ "threadId": "codex-1" });
    server.call_with("add", json!({ "items": ["Theirs"] }), meta);
    assert_eq!(env.session_file("codex-1").unwrap()["agent"], "codex");
    let meta = json!({ "antigravity.google/root_conversation_id": "agy-1" });
    server.call_with("add", json!({ "items": ["Theirs"] }), meta);
    assert_eq!(env.session_file("agy-1").unwrap()["agent"], "antigravity");
    let mut server = Server::started_by_pi(&env, None, "pi-1");
    server.call("add", json!({ "items": ["Mine"] }));
    assert_eq!(env.session_file("pi-1").unwrap()["agent"], "pi");
    // An agent that never says is known by the variable its session is in.
    let mut server = Server::start_as(&env, None, Some("cc-3"));
    server.call("add", json!({ "items": ["Mine"] }));
    let file = env.session_file("cc-3").unwrap();
    assert_eq!(file["agent"], "claude-code");
    assert_eq!(file.get("pane"), None);

    // The pane the server runs in, by the first terminal that names one.
    for (vars, pane) in [
        (&[("TMUX_PANE", "%3")][..], "tmux:%3"),
        (&[("ZELLIJ_PANE_ID", "4")], "zellij:4"),
        (&[("REX_BLOCK", "b7"), ("TMUX_PANE", "%3")], "rex:b7"),
    ] {
        let mut command = env.command(None, &env.work());
        command
            .envs(vars.iter().copied())
            .env("CLAUDE_CODE_SESSION_ID", pane);
        let mut server = Server::run(command);
        server.initialize(CLAUDE_CODE);
        server.call("add", json!({ "items": ["Mine"] }));
        assert_eq!(
            env.session_file(&pane.replace([':', '%'], "_")).unwrap()["pane"],
            pane
        );
    }
}

#[test]
fn outside_herdr_it_keeps_the_workspace_s_ledger() {
    let env = Env::new();
    let mut server = Server::start(&env, None);
    assert_eq!(
        server.call("list", json!({})),
        ("No dogears.".into(), false)
    );
    assert_eq!(
        server.call(
            "add",
            json!({ "items": ["Pick A or B", "pick a or b", "Ship it"] })
        ),
        ("1. Pick A or B\n2. Ship it\n".into(), false)
    );
    // The command line sees the same ledger, from the workspace's root.
    assert_eq!(env.ok(None, &["list"]), "1. Pick A or B\n2. Ship it\n");
    assert_eq!(
        server.call("done", json!({ "items": ["ship"] })),
        ("1. Pick A or B\n".into(), false)
    );
    assert_eq!(
        server.call("done", json!({ "items": ["1"] })),
        ("No dogears.".into(), false)
    );
    assert!(env.ledgers().is_empty());
}

#[test]
fn inside_herdr_it_keeps_the_terminal_s_label_and_honours_dismissals() {
    let env = Env::new();
    let mut server = Server::start(&env, Some("t8k"));
    server.call("add", json!({ "items": ["Pick A or B", "Parked: evals"] }));
    let label: Value = serde_json::from_str(&env.label("t8k").unwrap()).unwrap();
    assert_eq!(label[0]["t"], "Pick A or B");
    assert!(env.ledgers().is_empty());

    // Dismissed in Herdr's drawer: the next read sees it gone.
    env.set_label("t8k", &json!([label[1]]).to_string());
    assert_eq!(
        server.call("list", json!({})),
        ("1. Parked: evals\n".into(), false)
    );
    assert_eq!(
        server.call("done", json!({ "items": ["1"] })),
        ("No dogears.".into(), false)
    );
    assert_eq!(env.label("t8k"), None);
}

#[test]
fn done_names_what_matched_nothing_and_still_returns_the_ledger() {
    let env = Env::new();
    let mut server = Server::start(&env, Some("t8k"));
    server.call("add", json!({ "items": ["Pick a name", "Ship it"] }));
    // One closed already, a number out of range, and one that closes.
    assert_eq!(
        server.call("done", json!({ "items": ["Call Hans", "7", "ship"] })),
        (
            "No dogear matches \"Call Hans\".\nNo dogear matches \"7\".\n1. Pick a name\n".into(),
            false
        )
    );
    assert_eq!(env.label_texts("t8k"), ["Pick a name"]);
    assert_eq!(
        server.call("done", json!({ "items": ["1", "gone"] })),
        ("No dogear matches \"gone\".\nNo dogears.".into(), false)
    );
}

#[test]
fn a_failing_hc_is_a_tool_error_the_agent_reads() {
    let env = Env::new();
    let mut server = Server::start(&env, Some("gone"));
    assert_eq!(
        server.call("list", json!({})),
        ("error: no terminal \"gone\"".into(), true)
    );
}

#[test]
fn a_session_s_ledger_follows_it_to_a_server_started_elsewhere() {
    let env = Env::new();
    let mut server = Server::start_as(&env, Some("t8k"), Some("5e55-10"));
    server.call("add", json!({ "items": ["Pick A or B", "Parked: evals"] }));
    assert_eq!(env.label_texts("t8k"), ["Pick A or B", "Parked: evals"]);
    assert_eq!(env.session_file("5e55-10").unwrap()["terminal"], "t8k");
    // Dismissed in Herdr's drawer: the next read sees it gone.
    env.dismiss_all_but("t8k", &["Parked: evals"]);
    assert_eq!(
        server.call("list", json!({})),
        ("1. Parked: evals\n".into(), false)
    );
    drop(server);

    // Resumed in another terminal, then outside Herdr.
    let mut server = Server::start_as(&env, Some("rig/t3"), Some("5e55-10"));
    assert_eq!(
        server.call("list", json!({})),
        ("1. Parked: evals\n".into(), false)
    );
    assert_eq!(env.label_texts("rig/t3"), ["Parked: evals"]);
    assert_eq!(env.label("t8k"), None);
    drop(server);
    let mut server = Server::start_as(&env, None, Some("5e55-10"));
    assert_eq!(
        server.call("done", json!({ "items": ["parked"] })),
        ("No dogears.".into(), false)
    );
    // The command line, run by the same session, keeps the same ledger.
    assert_eq!(env.session("5e55-10", None, &["list"]), "");
}

#[test]
fn a_call_that_names_its_session_gets_that_session_s_ledger() {
    let env = Env::new();
    // As Codex runs it: no session id or terminal in the environment, the
    // thread's id beside every call.
    let mut server = Server::start(&env, None);
    let meta = json!({ "threadId": "codex-1", "progressToken": 1 });
    assert_eq!(
        server.call_with("add", json!({ "items": ["Theirs"] }), meta.clone()),
        ("1. Theirs\n".into(), false)
    );
    assert_eq!(
        server.call_with("list", json!({}), json!({ "threadId": "codex-2" })),
        ("No dogears.".into(), false)
    );
    assert_eq!(
        server.call("list", json!({})),
        ("No dogears.".into(), false)
    );
    assert_eq!(
        env.session_file("codex-1").unwrap()["dogears"][0]["t"],
        "Theirs"
    );
    assert!(env.ledgers().is_empty());
    assert_eq!(
        server.call_with("done", json!({ "items": ["1"] }), meta),
        ("No dogears.".into(), false)
    );
    assert_eq!(env.session_file("codex-1"), None);
}

#[test]
fn antigravity_names_the_conversation_beside_each_call() {
    let env = Env::new();
    // As Antigravity runs it: the terminal in the environment, no session
    // id, and beside every call the conversation the user started, which
    // a subagent's own is not.
    let mut server = Server::start(&env, Some("t8k"));
    let meta = json!({
        "antigravity.google/conversation_id": "agy-sub",
        "antigravity.google/root_conversation_id": "agy-1",
    });
    assert_eq!(
        server.call_with("add", json!({ "items": ["Theirs"] }), meta),
        ("1. Theirs\n".into(), false)
    );
    assert_eq!(
        env.session_file("agy-1").unwrap()["dogears"][0]["t"],
        "Theirs"
    );
    assert_eq!(env.session_file("agy-sub"), None);
    assert_eq!(env.mirror("t8k").unwrap()["session"], "agy-1");
}

const S: &str = "5e55-10";
const T: Option<&str> = Some("t8k");

#[test]
fn when_the_agent_hangs_up_its_session_s_dogears_leave_the_terminal() {
    let env = Env::new();
    let mut server = Server::start_as(&env, T, Some(S));
    server.call("add", json!({ "items": ["Pick A or B", "Parked: evals"] }));
    assert_eq!(env.label_texts("t8k"), ["Pick A or B", "Parked: evals"]);
    let file = env.session_file(S);
    server.hang_up();
    assert_eq!(env.label("t8k"), None);
    assert_eq!(env.mirror("t8k"), None);
    // The file keeps them, and the session's first call once resumed
    // brings them back.
    assert_eq!(env.session_file(S), file);
    let mut server = Server::start_as(&env, T, Some(S));
    assert_eq!(env.label("t8k"), None);
    assert_eq!(
        server.call("list", json!({})),
        ("1. Pick A or B\n2. Parked: evals\n".into(), false)
    );
    assert_eq!(env.label_texts("t8k"), ["Pick A or B", "Parked: evals"]);
    assert_eq!(env.mirror("t8k").unwrap()["session"], S);
}

#[test]
fn a_signal_ends_it_as_hanging_up_does() {
    let env = Env::new();
    for signal in ["-TERM", "-HUP", "-INT"] {
        let mut server = Server::start_as(&env, T, Some(S));
        assert_eq!(
            server.call("add", json!({ "items": ["Pick A or B"] })),
            ("1. Pick A or B\n".into(), false)
        );
        assert_eq!(env.label_texts("t8k"), ["Pick A or B"]);
        server.stop(signal);
        assert_eq!(env.label("t8k"), None, "{signal}");
        assert_eq!(env.mirror("t8k"), None, "{signal}");
        assert_eq!(
            env.session_file(S).unwrap()["dogears"][0]["t"],
            "Pick A or B"
        );
    }
}

#[test]
fn a_session_named_in_a_call_leaves_the_terminal_too() {
    let env = Env::new();
    // As Antigravity runs it, and Codex when it passes the terminal on.
    let mut server = Server::start(&env, T);
    for id in ["codex-1", "codex-2"] {
        let meta = json!({ "threadId": id });
        server.call_with("add", json!({ "items": [id] }), meta);
    }
    assert_eq!(env.label_texts("t8k"), ["codex-2"]);
    server.hang_up();
    assert_eq!(env.label("t8k"), None);
    assert_eq!(env.mirror("t8k"), None);
    for id in ["codex-1", "codex-2"] {
        assert_eq!(env.session_file(id).unwrap()["dogears"][0]["t"], id);
    }
}

#[test]
fn a_terminal_s_own_ledger_stays_when_the_agent_hangs_up() {
    let env = Env::new();
    // No session: the label is the ledger, not a mirror of one.
    let mut server = Server::start(&env, T);
    server.call("add", json!({ "items": ["On the label"] }));
    server.hang_up();
    assert_eq!(env.label_texts("t8k"), ["On the label"]);
}

#[test]
fn a_label_another_session_took_over_is_left_alone_at_the_end() {
    let env = Env::new();
    let mut server = Server::start_as(&env, T, Some(S));
    server.call("add", json!({ "items": ["Pick A or B"] }));
    env.session("next", T, &["add", "Theirs"]);
    let mirror = env.mirror("t8k");
    server.hang_up();
    assert_eq!(env.label_texts("t8k"), ["Theirs"]);
    assert_eq!(env.mirror("t8k"), mirror);
    assert_eq!(
        env.session_file(S).unwrap()["dogears"][0]["t"],
        "Pick A or B"
    );
}

#[test]
fn a_hand_off_since_its_last_call_stays_for_the_next_session() {
    let env = Env::new();
    let mut server = Server::start_as(&env, T, Some(S));
    server.call("add", json!({ "items": ["Pick A or B"] }));
    // Handed over by another session, from another terminal.
    env.session(
        "another",
        Some("rig/t3"),
        &["--terminal", "t8k", "add", "Review the PR"],
    );
    server.hang_up();
    // It is nobody's yet: the session keeps its own, and no more.
    assert_eq!(env.label_texts("t8k"), ["Review the PR"]);
    assert_eq!(env.mirror("t8k"), None);
    let file = env.session_file(S).unwrap();
    assert_eq!(file["dogears"].as_array().unwrap().len(), 1);
    assert_eq!(file["dogears"][0]["t"], "Pick A or B");
    assert_eq!(env.session("next", T, &["list"]), "1. Review the PR\n");
}

#[test]
fn a_dismissal_since_its_last_call_holds_when_the_session_is_resumed() {
    let env = Env::new();
    let mut server = Server::start_as(&env, T, Some(S));
    server.call("add", json!({ "items": ["Pick A or B", "Parked: evals"] }));
    env.dismiss_all_but("t8k", &["Parked: evals"]);
    server.hang_up();
    assert_eq!(env.label("t8k"), None);
    assert_eq!(env.mirror("t8k"), None);
    let file = env.session_file(S).unwrap();
    assert_eq!(file["dogears"].as_array().unwrap().len(), 1);
    assert_eq!(file["dogears"][0]["t"], "Parked: evals");
    assert_eq!(env.session(S, T, &["list"]), "1. Parked: evals\n");

    // The last one dismissed leaves no file.
    let mut server = Server::start_as(&env, T, Some(S));
    server.call("list", json!({}));
    env.dismiss_all_but("t8k", &[]);
    server.hang_up();
    assert_eq!(env.mirror("t8k"), None);
    assert_eq!(env.session_file(S), None);
}

/// How an agent starts a server: with `initialize`, or with
/// `server/discover` alone. Claude Code does either, by its version.
type Start = fn(&str, &Env, Option<&str>, Option<&str>) -> Server;
const STARTS: [Start; 2] = [Server::initialized_by, Server::discovered_by];

#[test]
fn started_by_claude_code_a_resumed_session_shows_its_dogears_at_once() {
    for start in STARTS {
        let env = Env::new();
        let mut server = Server::start_as(&env, T, Some(S));
        server.call("add", json!({ "items": ["Pick A or B"] }));
        server.hang_up();
        assert_eq!(env.label("t8k"), None);

        let mut server = start(CLAUDE_CODE, &env, T, Some(S));
        server.settle();
        assert_eq!(env.label_texts("t8k"), ["Pick A or B"]);
        assert_eq!(env.mirror("t8k").unwrap()["session"], S);
        // Having shown them, it takes them off again as it ends.
        server.hang_up();
        assert_eq!(env.label("t8k"), None);
        assert_eq!(
            env.session_file(S).unwrap()["dogears"][0]["t"],
            "Pick A or B"
        );
    }
}

#[test]
fn started_by_claude_code_a_new_session_clears_what_another_left() {
    for start in STARTS {
        let env = Env::new();
        // An earlier session, whose server never got to take them off.
        env.session("earlier", T, &["add", "Pick A or B"]);
        env.ok(T, &["add", "Call Hans"]);
        let earlier = env.session_file("earlier");

        let mut server = start(CLAUDE_CODE, &env, T, Some(S));
        server.settle();
        // Only what was handed over since is the new session's.
        assert_eq!(env.label_texts("t8k"), ["Call Hans"]);
        assert_eq!(env.mirror("t8k").unwrap()["session"], S);
        assert_eq!(env.session_file("earlier"), earlier);
    }
}

#[test]
fn started_by_another_agent_it_loads_nothing_until_a_call() {
    for start in STARTS {
        let env = Env::new();
        env.session(S, T, &["add", "Pick A or B"]);
        let labels = env.state();
        // An agent started from Claude Code's shell, in a terminal of its
        // own, with the session id it inherited.
        // Pi without Dogear's extension is one too.
        for client in ["antigravity-client", PI] {
            let mut server = start(client, &env, Some("rig/t3"), Some(S));
            server.settle();
            assert_eq!(env.state(), labels);
            assert_eq!(env.session_file(S).unwrap()["terminal"], "t8k");
            // Nor has it a session to take off a terminal as it ends.
            server.hang_up();
            assert_eq!(env.state(), labels);
        }
    }
}

#[test]
fn started_by_pi_s_extension_a_session_shows_its_dogears_at_once() {
    let env = Env::new();
    // An earlier session, whose server never got to take them off.
    env.session("earlier", T, &["add", "Call Hans"]);
    let mut server = Server::started_by_pi(&env, T, "pi-1");
    server.settle();
    assert_eq!(env.label("t8k"), None);
    server.call("add", json!({ "items": ["Pick A or B"] }));
    assert_eq!(env.mirror("t8k").unwrap()["session"], "pi-1");
    server.hang_up();
    assert_eq!(env.label("t8k"), None);

    // Resumed, they're back before any call.
    let mut server = Server::started_by_pi(&env, T, "pi-1");
    server.settle();
    assert_eq!(env.label_texts("t8k"), ["Pick A or B"]);
}

/// A Claude Code background job and its session.
const JOB: &str = "0b5e55ed";
const J: &str = "0b5e55ed-4c1d-4e0a-9b7e-2f6d3a1c8e55";

/// A job's server, as Claude Code's daemon starts it: with the terminal
/// the daemon was started in, where an agent of its own, `theirs`, has a
/// dogear, and which runs this test, as it runs the daemon while the
/// Claude Code that started it lives. Terminals `t9v` and `t4q` are
/// there for a viewer.
fn job_server(env: &Env) -> Server {
    let mut state = env.state();
    for terminal in ["t9v", "t4q"] {
        if state.get(terminal).is_none() {
            state[terminal] = json!({});
        }
    }
    env.set_state(&state);
    env.set_pid("t8k", std::process::id());
    env.session("theirs", T, &["add", "Theirs"]);
    Server::discovered_in(Some(JOB), CLAUDE_CODE, env, T, Some(J))
}

/// `process` parked the job, and runs in `terminal`.
fn park(env: &Env, process: &Process, terminal: &str) {
    env.set_pid(terminal, process.pid());
    let record = json!({
        "pid": process.pid(),
        "sessionId": "0919a1ed-7a3b-4f2c-8d6e-5b4c3a2f1e0d",
        "procStart": proc_start(process.pid()),
        "kind": "interactive",
        "parkedJobId": JOB,
    });
    env.set_record(process.pid(), &record);
}

#[test]
fn a_job_s_server_leaves_the_daemon_s_terminal_alone() {
    let env = Env::new();
    let mut server = job_server(&env);
    server.settle();
    let labels = env.state();
    assert_eq!(env.label_texts("t8k"), ["Theirs"]);
    assert_eq!(
        server.call("add", json!({ "items": ["Pick A or B"] })),
        ("1. Pick A or B\n".into(), false)
    );
    assert_eq!(env.state(), labels);
    server.hang_up();
    assert_eq!(env.state(), labels);
    assert_eq!(
        env.session_file(J).unwrap()["dogears"][0]["t"],
        "Pick A or B"
    );
}

#[test]
fn a_job_s_dogears_follow_its_viewer_and_leave_with_it() {
    let env = Env::new();
    let mut server = job_server(&env);
    let mut process = Process::start();
    park(&env, &process, "t9v");
    server.call("add", json!({ "items": ["Pick A or B"] }));
    assert_eq!(env.label_texts("t9v"), ["Pick A or B"]);
    assert_eq!(env.mirror("t9v").unwrap()["session"], J);

    // The viewer exits: at the next call the dogears leave its terminal,
    // and stay in the file.
    process.end();
    assert_eq!(
        server.call("list", json!({})),
        ("1. Pick A or B\n".into(), false)
    );
    assert_eq!(env.label("t9v"), None);
    assert_eq!(env.mirror("t9v"), None);

    // Parked again from another terminal, they show there, until the
    // server ends.
    let process = Process::start();
    park(&env, &process, "t4q");
    server.call("add", json!({ "items": ["Ship it"] }));
    assert_eq!(env.label_texts("t4q"), ["Pick A or B", "Ship it"]);
    assert_eq!(env.label("t9v"), None);
    server.hang_up();
    assert_eq!(env.label("t4q"), None);
    assert_eq!(env.label_texts("t8k"), ["Theirs"]);
    assert_eq!(
        env.session_file(J).unwrap()["dogears"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn a_job_s_server_takes_on_the_original_s_dogears_as_it_starts() {
    let env = Env::new();
    let original = "0919a1ed-7a3b-4f2c-8d6e-5b4c3a2f1e0d";
    let mut state = env.state();
    state["t9v"] = json!({});
    env.set_state(&state);
    env.session(original, Some("t9v"), &["add", "Alpha", "Beta"]);
    env.dismiss_all_but("t9v", &["Beta"]);
    let process = Process::start();
    park(&env, &process, "t9v");
    // A job from before it took anything on, restarted on this build.
    let mut server = job_server(&env);
    server.settle();
    assert_eq!(env.label_texts("t9v"), ["Beta"]);
    assert_eq!(env.mirror("t9v").unwrap()["session"], J);
    assert_eq!(env.session_file(J).unwrap()["adopted"], original);
    assert_eq!(env.session_file(original), None);
    assert_eq!(server.call("list", json!({})), ("1. Beta\n".into(), false));
}
