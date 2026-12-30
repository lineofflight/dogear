# Dogear

An open loops ledger for coding agents.

Conversations with agents pivot all the time. Dogear keeps unanswered questions, pending choices and parked ideas from getting buried when they do. It works with any agent that runs MCP servers, and shows your open loops in your terminal, a status line or Herdr.

## Install

```
curl -fsSL https://lineofflight.dev/dogear/install.sh | sh
```

Or with Homebrew:

```
brew install lineofflight/tap/dogear
```

Or from source, with Rust 1.92 or later:

```
cargo install --git https://github.com/lineofflight/dogear
```

`dogear --help` lists the commands, and `dogear doctor` says how Dogear is installed and set up where you run it.

Dogear never replaces itself. `dogear mcp` looks for a new release once a day and only notes it: `dogear` and `dogear doctor` then say there is one, and `dogear upgrade` installs it. `dogear upgrade --check` looks now. Set `DOGEAR_NO_UPDATE=1` to turn the daily check off. Homebrew's copy is left to `brew upgrade dogear`.

## Adding it to an agent

```
dogear setup
```

This adds Dogear to Claude Code, Codex, Antigravity and Pi, whichever are on your `PATH`, and installs the Herdr mod if you have Herdr. Run again, it leaves alone what's already set up. An upgrade updates the mod, the Antigravity plugin and the Pi extension with it; after `brew upgrade dogear`, run `dogear setup` for that.

For Claude Code it also sets the status line to `dogear status`, in `~/.claude/settings.json`, unless you have one: yours is left as it is (see [Status line](#status-line) to add the count to it).

Other agents that run stdio MCP servers take the same command, `dogear mcp`. The server tells the agent when to use it, so there's nothing to add to your `AGENTS.md`.

By hand, Claude Code:

```
claude mcp add --scope user dogear -- dogear mcp
```

Codex, in `~/.codex/config.toml`, with the terminal or pane it runs in passed on and the tools approved:

```toml
[mcp_servers.dogear]
command = "dogear"
args = ["mcp"]
env_vars = ["HC_TERMINAL_ID", "REX_BLOCK", "TMUX_PANE", "ZELLIJ_PANE_ID"]
default_tools_approval_mode = "approve"
```

Antigravity, from a clone of this repository (see [the plugin's README](integrations/agy/README.md)): `agy mcp add dogear dogear mcp`, then `agy plugin install ./integrations/agy` and `agy plugin enable dogear`.

Pi, also from a clone: copy `integrations/pi/dogear.ts` to `~/.pi/agent/extensions/` (see [the extension's README](integrations/pi/README.md)). Don't add Dogear to Pi's `mcp.json` as well: that entry wins, and gets no session id.

## Your open loops

In an agent's shell, `dogear` prints that session's loops. In your own, it prints those of every session in the workspace, each under its session, with how to resume it:

```
$ dogear
claude-code 3f2a9c1b · active 18m ago · claude --resume 3f2a9c1b-4d5e-4f60-8a71-b2c3d4e5f607
  [a3f1] Decide retry limit (18m)
  [c09e] Review the PR draft (4h)

codex 0199aaaa · active 2d ago · codex resume 0199aaaa-1111-7000-8000-000000000002
  [7be2] Rename the CLI (2d)
```

Each loop has a short id. `dogear done a3f1` closes that one, in whichever session has it, and so does text found in it, as long as only one loop has it: `dogear done retry`. Text found in several closes none of them and lists them instead. `--session 3f2a` before a command, the start of a session's id, works in that session's ledger: `dogear --session 3f2a add "Check the logs"`. `dogear list --json` prints the same loops as JSON.

`dogear ui`, or `dogear pick`, shows them on a full screen that follows changes as they happen. Arrows or `j` and `k` move, `/` searches, Enter copies the loop, `d` dismisses it, `u` takes that back and `q` quits. `--all` shows every workspace's and `--session 3f2a` one session's. `--print` prints the loop you pick to stdout instead of copying it, for a script: `loop=$(dogear ui --print)`.

## Status line

`dogear status` prints the count and the oldest loop's age, `3 open · 2d`, and nothing when none are open, so it fits a status line or prompt. It finds the session by what it is given: `--session`, Claude Code's status line input, an agent's shell, or the Rex block, tmux pane or Zellij pane the session runs in. With none of those it counts the workspace's.

- Claude Code: `dogear setup` sets it. To add the count to a status line of your own, pipe the input your script gets to `dogear status`.
- tmux: `set -g status-right '#(TMUX_PANE=#{pane_id} dogear status)'`
- Pi: its footer shows the count, through the extension.

`--color=always` colors it amber after a day and coral after three, `--json` prints the numbers.

An agent can't know what your terminal shows. Once `dogear status` has run in the last week, or inside Herdr, it keeps the ledger out of its replies. Otherwise a reply that added or closed a loop ends with a line like "Dogear: 3 open."

## Herdr

`dogear setup` installs the mod when it finds Herdr, and `dogear herdr install` installs it alone. Then open it once on each layout you use:

```
herdr-app do mod.open '{"name":"dogear"}'
```

Or open `Dogear` from the command palette (Cmd+Shift+P on macOS, Ctrl+Shift+P on Linux). Run either command again after upgrading Dogear, and `dogear herdr uninstall` to remove the mod.

A `<n> dogears` button at the top right, beside Files and Changes, counts the focused session's open loops. Click it for a searchable list: Enter pastes a loop into the prompt without sending it, and Cmd+Backspace or its `×` dismisses it. Each loop's ring fills as it waits, turning amber after a day and coral after three. Bind `dogear.toggle` to a key to open the list from the keyboard.

## Rex

`integrations/rex/dogear.lua` adds an action that opens `dogear ui` in a split and pastes the loop you pick into the terminal you came from, without sending it. See [its README](integrations/rex/README.md).

## How it works

The agent records a loop when the conversation moves past a question or idea, and closes it once it's settled. Each agent session has its own ledger: resume the session, in Herdr or out, and its loops come back. A new session starts empty, and can take on what an ended one left (below). A Claude Code session moved to the background takes its loops along, and shows them in the tab you watch it from. Ledgers live under `~/.local/state/dogear`, or `$XDG_STATE_HOME/dogear` if set.

When an agent crashes, the computer restarts or you switch agents, pick up what the ended sessions left in the same workspace. Each git worktree is a workspace of its own.

```
dogear adopt --list       # see what's there
dogear adopt 0198c0de     # take on one session's, by the start of its id
dogear adopt --all
dogear adopt              # inside Herdr: the last session's
dogear adopt --drop 0198  # delete them instead; also takes --all
```

Outside Herdr a session still running looks like one that ended, so there `dogear adopt` alone takes none and lists them for you to name one.

Known gaps:

- After `/clear` in Claude Code, loops stay with the old session until Claude Code restarts.
- Without the `env_vars` line above, Codex doesn't show its loops in Herdr.
- `dogear` run in the shell of a Pi started from another agent's shell uses that agent's ledger. The tools use Pi's.
- A Claude Code background job opened with `claude attach` shows its loops in no tab.
- `dogear adopt --all` can't tell a running session that shows its loops in no Herdr tab from an ended one: check `--list` first.
- Without the `env_vars` line above, `dogear status` doesn't find a Codex session by its tmux or Zellij pane until `dogear` has run in its shell.

## Development

```
cargo test
cargo clippy --all-targets -- -D warnings
node --test tests/test_herdr_logic.mjs
```

See [AGENTS.md](AGENTS.md) for CI, releases and evals.

## License

MIT
