//! The `dogear` command line, as the Python prototype had it, plus an
//! agent session's own ledger, every session's in the workspace for a
//! person at a shell, `dogear ui`, `dogear adopt`, `dogear status`,
//! `dogear doctor`, `dogear instructions`, `dogear mcp`, `dogear setup`,
//! `dogear upgrade` and `dogear herdr`.

use dogear::adopt::{self, Orphan};
use dogear::ledger::{self, now};
use dogear::store::{self, Error, Store};
use dogear::workspace;
use std::io::{IsTerminal, Write};
use std::process::ExitCode;

const USAGE: &str = "Usage: dogear [--session <id-prefix>] [list [--json] | add <text>... | done <idx-id-or-match>... | clear | ui [--all] [--session <id-prefix>] [--print | --rex-target <block>] | adopt [--list | --all | <id-prefix>] | adopt --drop [--all | <id-prefix>] | status [--json] [--session <id>] [--color=auto|always|never] | instructions | doctor | mcp | setup | upgrade [--check] | herdr install | herdr uninstall]";

const HELP: &str = "
Commands:
  list [--json]              Print the dogears, numbered, each with its id and
                             age (the default); outside an agent's session, also
                             those of every session in this workspace
  add <text>...              Record each text as a dogear
  done <idx-id-or-match>...  Close dogears by number, by id, or by text only one contains
  clear                      Close them all
  ui                         Browse the dogears of this workspace's sessions, to
                             search, copy, dismiss and undo; also `dogear pick`
  ui --all                   Those of every workspace
  ui --session <id-prefix>   Those of one session
  ui --print                 Print the dogear picked and exit, rather than copy it
  ui --rex-target <block>    Paste it into that Rex block and exit
  adopt <id-prefix>          Take on the dogears of the ended session whose id starts so
  adopt --all                Take on those of every ended session
  adopt --list               Print them, changing nothing
  adopt --drop [...]         Delete them instead: <id-prefix> or --all
  status [--json]            Print how many are open and the oldest's age, as
                             \"3 open · 2d\", for a status line; nothing with none
  instructions               Print what mcp tells an agent here
  doctor                     Print how Dogear is installed and set up here
  mcp                        Serve list, add and done as MCP tools over stdio
  setup                      Add Dogear to the agents found here, Herdr and Rex
  upgrade                    Install the latest release
  upgrade --check            Look for one and install nothing, as mcp does daily
  herdr install              Install or update the Herdr mod
  herdr uninstall            Remove the Herdr mod

Options:
  --session <id-prefix>      Use the ledger of that session in this workspace
  -h, --help                 Print this help
  -V, --version              Print the version
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    ExitCode::from(run(&args))
}

fn usage() -> u8 {
    eprintln!("{USAGE}");
    2
}

fn failed(e: Error) -> u8 {
    eprintln!("{}", e.message);
    u8::try_from(e.code)
        .ok()
        .filter(|code| *code != 0)
        .unwrap_or(1)
}

/// Prints to stdout, a reader that went away aside.
fn print(text: &str) {
    let _ = std::io::stdout().lock().write_all(text.as_bytes());
}

/// An ended session, as `workspace::header` has it, and its dogears.
fn describe(orphan: &Orphan) -> String {
    let now = now();
    let header = workspace::header(orphan.agent.as_deref(), &orphan.id, orphan.used, now);
    let mut text = format!("{header}\n");
    for entry in &orphan.dogears {
        text += &format!("  {}\n", ledger::line(entry, now));
    }
    text
}

/// `dogear adopt`, into `store`. None when `args` make no sense.
fn adopt(store: &Store, args: &[String]) -> Option<Result<(), Error>> {
    let (mut list, mut all, mut drop, mut prefix) = (false, false, false, None);
    for arg in args {
        match arg.trim() {
            "--list" => list = true,
            "--all" => all = true,
            "--drop" => drop = true,
            id if id.is_empty() || id.starts_with('-') || prefix.is_some() => return None,
            id => prefix = Some(id),
        }
    }
    if (list && args.len() > 1) || (all && prefix.is_some()) {
        return None;
    }
    let mut orphans = adopt::find(store);
    if let Some(prefix) = prefix {
        orphans = match adopt::pick(orphans, prefix) {
            Ok(orphan) => vec![orphan],
            Err(e) => return Some(Err(e)),
        };
    } else if orphans.is_empty() {
        eprintln!("dogear: no orphaned dogears");
        return Some(Ok(()));
    } else if !list && !all {
        // Nothing tells a session at work from one that ended, and taking
        // one's dogears empties its ledger, so the choice is the person's.
        print(&orphans.iter().map(describe).collect::<String>());
        return Some(Err(Error::new(
            "dogear: a session still running looks like one that ended; say which to take by its <id-prefix>, or --all",
        )));
    }

    if list {
        print(&orphans.iter().map(describe).collect::<String>());
        return Some(Ok(()));
    }
    if drop {
        return Some(orphans.iter().try_for_each(|orphan| {
            orphan.drop()?;
            print(&format!("Dropped {}", describe(orphan)));
            Ok(())
        }));
    }
    Some(adopt::take(store, orphans).map(|entries| print(&ledger::numbered(&entries, now()))))
}

/// Whose dogears a command works on.
enum Scope {
    /// One ledger: an agent session's, its own or the one named.
    Ledger(Store),
    /// A person at a shell, as no agent session: every session's in the
    /// workspace to read and close in, and this ledger of their own to
    /// add to.
    Workspace(Store),
}

/// Prints `text`, or to a person looking at nothing, that there is
/// nothing.
fn print_dogears(text: &str) {
    if text.is_empty() && std::io::stdout().is_terminal() {
        print("No dogears.\n");
    } else {
        print(text);
    }
}

/// Says on stderr what `done` closed nothing for: `missed`, and
/// `ambiguous`, each with a line for every dogear it matched. Whether
/// anything was refused, as the exit code says.
fn refused(missed: &[String], ambiguous: &[(String, Vec<String>)]) -> bool {
    for token in missed {
        eprintln!("dogear: no dogear matches {token:?}");
    }
    for (token, matched) in ambiguous {
        eprint!("dogear: {}", ledger::ambiguity(token, matched));
    }
    !ambiguous.is_empty()
}

/// `list`, `add`, `done` and `clear`. None when `cmd` and `args` make no
/// sense; else the exit code.
fn ledger_command(scope: &Scope, cmd: &str, args: &[String]) -> Option<Result<u8, Error>> {
    let now = now();
    let json = args.iter().any(|arg| arg == "--json");
    Some(match (scope, cmd) {
        (Scope::Ledger(store), "list") => store.load().map(|entries| {
            if json {
                print(&format!("{}\n", ledger::serialize(&entries)));
            } else {
                print_dogears(&ledger::numbered(&entries, now));
            }
            0
        }),
        (Scope::Workspace(own), "list") => workspace::groups(own).map(|groups| {
            if json {
                print(&format!("{}\n", workspace::json(&groups)));
            } else {
                print_dogears(&workspace::render(&groups, now));
                if std::io::stdout().is_terminal()
                    && let Some(tag) = dogear::upgrade::available()
                {
                    eprintln!("dogear: {tag} is available: dogear upgrade");
                }
            }
            0
        }),
        (Scope::Ledger(store) | Scope::Workspace(store), "add") if !args.is_empty() => {
            store.load().and_then(|mut entries| {
                if ledger::add(&mut entries, args, now) {
                    store.save(&entries)?;
                }
                match scope {
                    Scope::Ledger(_) => print(&ledger::numbered(&entries, now)),
                    Scope::Workspace(own) => {
                        print(&workspace::render(&workspace::groups(own)?, now))
                    }
                }
                Ok(0)
            })
        }
        (Scope::Ledger(store), "done") if !args.is_empty() => store.load().and_then(|entries| {
            let done = ledger::done(&entries, args);
            if done.left != entries {
                store.save(&done.left)?;
            }
            let ambiguous: Vec<(String, Vec<String>)> = done
                .ambiguous
                .iter()
                .map(|(token, matched)| {
                    let lines = matched.iter().map(|entry| ledger::line(entry, now));
                    (token.clone(), lines.collect())
                })
                .collect();
            print(&ledger::numbered(&done.left, now));
            Ok(u8::from(refused(&done.missed, &ambiguous)))
        }),
        (Scope::Workspace(own), "done") if !args.is_empty() => {
            workspace::groups(own).and_then(|mut groups| {
                let done = workspace::done(&mut groups, args, now)?;
                print(&workspace::render(&groups, now));
                Ok(u8::from(refused(&done.missed, &done.ambiguous)))
            })
        }
        (Scope::Ledger(store) | Scope::Workspace(store), "clear") => store.save(&[]).map(|()| 0),
        (Scope::Ledger(store) | Scope::Workspace(store), "adopt") => {
            adopt(store, args)?.map(|()| 0)
        }
        _ => return None,
    })
}

fn run(argv: &[String]) -> u8 {
    let mut session = None;
    let mut i = 0;
    while let Some(arg) = argv.get(i) {
        let (id, used) = if let Some(id) = arg.strip_prefix("--session=") {
            (Some(id), 1)
        } else if arg == "--session" {
            (argv.get(i + 1).map(String::as_str), 2)
        } else if arg == "-h" || arg == "--help" {
            print(&format!("{USAGE}\n{HELP}"));
            return 0;
        } else if arg == "-V" || arg == "--version" {
            print(concat!("dogear ", env!("CARGO_PKG_VERSION"), "\n"));
            return 0;
        } else {
            break;
        };
        let Some(id) = id else {
            return usage();
        };
        session = Some(id.trim().to_string());
        i += used;
    }
    let (cmd, args) = match argv[i..].split_first() {
        Some((cmd, args)) => (cmd.as_str(), args),
        None => ("list", &[][..]),
    };
    let session = session.filter(|id| !id.is_empty());

    // The agents' configs, the Herdr mod's files and the binary, which no
    // ledger has a part in. `setup --refresh` is for `upgrade` to run with
    // the new binary, so it stays out of the help.
    let ok = match (cmd, args) {
        ("setup", []) => Some(dogear::setup::run()),
        ("setup", [flag]) if flag == "--refresh" => Some(dogear::setup::refresh()),
        ("upgrade", []) => Some(dogear::upgrade::run()),
        ("upgrade", [flag]) if flag == "--check" => Some(dogear::upgrade::check()),
        ("doctor", []) => {
            dogear::doctor::run();
            Some(true)
        }
        ("instructions", []) => {
            print(&format!("{}\n", dogear::mcp::instructions_here()));
            Some(true)
        }
        ("setup" | "upgrade" | "doctor" | "instructions", _) => return usage(),
        _ => None,
    };
    if let Some(ok) = ok {
        return if ok { 0 } else { 1 };
    }
    if cmd == "herdr" {
        let result = match args {
            [sub] if sub == "install" => dogear::herdr::install(),
            [sub] if sub == "uninstall" => dogear::herdr::uninstall(),
            _ => return usage(),
        };
        return match result {
            Ok(()) => 0,
            Err(message) => {
                eprintln!("dogear: {message}");
                1
            }
        };
    }
    if cmd == "status" {
        // The session may be named before the command, as for the rest.
        let mut args = args.to_vec();
        args.extend(session.map(|id| format!("--session={id}")));
        return match dogear::status::run(&args) {
            Some(()) => 0,
            None => usage(),
        };
    }

    if cmd == "ui" || cmd == "pick" {
        if args.iter().any(|arg| arg == "-h" || arg == "--help") {
            print(&format!("{USAGE}\n{HELP}"));
            return 0;
        }
        return match dogear::ui::Options::parse(args, session) {
            Some(options) => match dogear::ui::run(options) {
                Ok(()) => 0,
                Err(e) => failed(e),
            },
            None => usage(),
        };
    }

    // The ledger of the session the command runs in, which a call to the
    // MCP server may name itself, with the agent whose session it is;
    // with no session, the workspace's file.
    let open = |named: Option<String>, agent: Option<String>| {
        let (session, agent) = match named {
            Some(session) => (Some(session), agent),
            None => (
                store::session_from_env(),
                agent.or_else(store::agent_from_env),
            ),
        };
        Ok(Store::open(session)?.by(agent))
    };
    if cmd == "mcp" {
        if session.is_some() {
            return usage();
        }
        dogear::upgrade::check_daily();
        return match dogear::mcp::serve(open) {
            Ok(()) => 0,
            Err(e) => failed(Error {
                message: format!("dogear: {e}"),
                code: 1,
            }),
        };
    }
    // A session named is that one, wherever the command runs. As an
    // agent's session a command works on that ledger alone; as none, on
    // the workspace's.
    let scope = match &session {
        Some(prefix) => workspace::session(prefix).map(Scope::Ledger),
        None => open(None, None).map(|store| match store {
            Store::Session { .. } => Scope::Ledger(store),
            store => Scope::Workspace(store),
        }),
    };
    let scope = match scope {
        Ok(scope) => scope,
        Err(e) => return failed(e),
    };
    match ledger_command(&scope, cmd, args) {
        Some(Ok(code)) => code,
        Some(Err(e)) => failed(e),
        None => usage(),
    }
}
