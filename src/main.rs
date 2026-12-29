//! The `dogear` command line, as the Python prototype had it, plus an
//! agent session's own ledger, a workspace's outside Herdr, `dogear adopt`,
//! `dogear mcp`, `dogear setup`, `dogear upgrade` and `dogear herdr`.

use dogear::adopt::{self, Orphan};
use dogear::job;
use dogear::ledger;
use dogear::store::{self, Error, Store};
use std::io::Write;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

const USAGE: &str = "Usage: dogear [--terminal <id>] [list [--json] | add <text>... | done <idx-or-match>... | clear | adopt [--list | --all | <id-prefix>] | adopt --drop [--all | <id-prefix>] | mcp | setup | upgrade | herdr install | herdr uninstall]";

const HELP: &str = "
Commands:
  list [--json]           Print the open loops, numbered (the default)
  add <text>...           Record each text as a loop
  done <idx-or-match>...  Close loops by number or by text they contain
  clear                   Close them all
  adopt [<id-prefix>]     Take on the loops the last session to end here left,
                          or those of the session whose id starts so
  adopt --all             Take on those of every ended session
  adopt --list            Print them, changing nothing
  adopt --drop [...]      Delete them instead: the last one's, <id-prefix> or --all
  mcp                     Serve these as MCP tools over stdio
  setup                   Add Dogear to the agents found here, and the Herdr mod
  upgrade                 Install the latest release, as mcp does daily
  herdr install           Install or update the Herdr mod
  herdr uninstall         Remove the Herdr mod

Options:
  --terminal <id>         Use that Herdr terminal's ledger, to hand a loop over
  -h, --help              Print this help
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

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// How long ago `then` was, in its largest whole unit.
fn ago(then: SystemTime) -> String {
    let minutes = then.elapsed().unwrap_or_default().as_secs() / 60;
    match minutes {
        0 => "just now".into(),
        1..60 => format!("{minutes}m ago"),
        60..1440 => format!("{}h ago", minutes / 60),
        _ => format!("{}d ago", minutes / 1440),
    }
}

/// An ended session's short id, when it was last used, and its loops.
fn describe(orphan: &Orphan) -> String {
    let id: String = orphan.id.chars().take(8).collect();
    let mut text = format!("{id}  {}\n", ago(orphan.used));
    for line in ledger::numbered(&orphan.loops).lines() {
        text += &format!("  {line}\n");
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
    let mut left = 0;
    if let Some(prefix) = prefix {
        orphans = match adopt::pick(orphans, prefix) {
            Ok(orphan) => vec![orphan],
            Err(e) => return Some(Err(e)),
        };
    } else if orphans.is_empty() {
        eprintln!("dogear: no orphaned loops");
        return Some(Ok(()));
    } else if !list && !all {
        left = orphans.len() - 1;
        orphans.truncate(1);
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
    Some(adopt::take(store, orphans).map(|entries| {
        print(&ledger::numbered(&entries));
        if left > 0 {
            let sessions = if left == 1 {
                "session remains"
            } else {
                "sessions remain"
            };
            eprintln!("dogear: {left} older orphaned {sessions} (run `dogear adopt --list`)");
        }
    }))
}

fn run(argv: &[String]) -> u8 {
    let mut terminal = None;
    let mut i = 0;
    while let Some(arg) = argv.get(i) {
        if arg == "--terminal" {
            let Some(id) = argv.get(i + 1) else {
                return usage();
            };
            terminal = Some(id.trim().to_string());
            i += 2;
        } else if let Some(id) = arg.strip_prefix("--terminal=") {
            terminal = Some(id.trim().to_string());
            i += 1;
        } else if arg == "-h" || arg == "--help" {
            print(&format!("{USAGE}\n{HELP}"));
            return 0;
        } else {
            break;
        }
    }
    let (cmd, args) = match argv[i..].split_first() {
        Some((cmd, args)) => (cmd.as_str(), args),
        None => ("list", &[][..]),
    };

    // The agents' configs, the Herdr mod's files and the binary, which no
    // ledger has a part in. `setup --refresh` is for `upgrade` to run with
    // the new binary, so it stays out of the help.
    let ok = match (cmd, args) {
        ("setup", []) => Some(dogear::setup::run()),
        ("setup", [flag]) if flag == "--refresh" => Some(dogear::setup::refresh()),
        ("upgrade", []) => Some(dogear::upgrade::run()),
        ("setup" | "upgrade", _) => return usage(),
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

    // A terminal given outright is that terminal's label, whoever asks:
    // how one session hands a loop to another. Else the ledger of the
    // session the command runs in, which a call to the MCP server may
    // name itself; with no session, the terminal's label inside Herdr
    // and the workspace's file outside it. The terminal is the one the
    // environment names, but in a Claude Code background job, found
    // anew for each call, as a job's can change while its server runs.
    let terminal = terminal.filter(|id| !id.is_empty());
    let open = move |session: Option<String>| match &terminal {
        Some(terminal) => Ok(Store::Herdr {
            terminal: terminal.clone(),
        }),
        None => {
            let session = session.or_else(store::session_from_env);
            let place = job::place(session.as_deref(), store::terminal_from_env());
            Ok(Store::open(session, place.terminal)?.moved_from(place.origin))
        }
    };
    if cmd == "mcp" {
        dogear::upgrade::check_daily();
        return match dogear::mcp::serve(open) {
            Ok(()) => 0,
            Err(e) => failed(Error {
                message: format!("dogear: {e}"),
                code: 1,
            }),
        };
    }
    let store = match open(None) {
        Ok(store) => store,
        Err(e) => return failed(e),
    };

    let result = match cmd {
        "list" => store.load().map(|entries| {
            if args.iter().any(|arg| arg == "--json") {
                print(&format!("{}\n", ledger::json(&entries)));
            } else {
                print(&ledger::numbered(&entries));
            }
        }),
        "add" if !args.is_empty() => store.load().and_then(|mut entries| {
            if ledger::add(&mut entries, args, now()) {
                store.save(&entries)?;
            }
            print(&ledger::numbered(&entries));
            Ok(())
        }),
        "done" if !args.is_empty() => store.load().and_then(|entries| {
            let (left, missed) = ledger::done(&entries, args);
            if left != entries {
                store.save(&left)?;
            }
            for token in &missed {
                eprintln!("dogear: no open loop matches {token:?}");
            }
            print(&ledger::numbered(&left));
            Ok(())
        }),
        "clear" => store.clear(),
        "adopt" => match adopt(&store, args) {
            Some(result) => result,
            None => return usage(),
        },
        _ => return usage(),
    };
    match result {
        Ok(()) => 0,
        Err(e) => failed(e),
    }
}
