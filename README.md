# Dogear

An open loops ledger for coding agents.

Conversations with agents pivot all the time. Dogear keeps unanswered questions, pending choices and parked ideas from getting buried when they do. It works with any agent that runs MCP servers, and shows your open loops in Herdr.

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

`dogear --help` lists the commands.

Dogear updates itself: `dogear mcp` looks for a new release once a day, and `dogear upgrade` looks now. Set `DOGEAR_NO_UPDATE=1` to turn the daily check off. Homebrew's copy is left to `brew upgrade dogear`.

## Adding it to an agent

```
dogear setup
```

This adds Dogear to Claude Code, Codex, Antigravity and Pi, whichever are on your `PATH`, and installs the Herdr mod if you have Herdr. Run again, it leaves alone what's already set up. An upgrade updates the mod, the Antigravity plugin and the Pi extension with it; after `brew upgrade dogear`, run `dogear setup` for that.

Other agents that run stdio MCP servers take the same command, `dogear mcp`. The server tells the agent when to use it, so there's nothing to add to your `AGENTS.md`.

By hand, Claude Code:

```
claude mcp add --scope user dogear -- dogear mcp
```

Codex, in `~/.codex/config.toml`, with the Herdr terminal passed on and the tools approved:

```toml
[mcp_servers.dogear]
command = "dogear"
args = ["mcp"]
env_vars = ["HC_TERMINAL_ID"]
default_tools_approval_mode = "approve"
```

Antigravity, from a clone of this repository (see [the plugin's README](integrations/agy/README.md)): `agy mcp add dogear dogear mcp`, then `agy plugin install ./integrations/agy` and `agy plugin enable dogear`.

Pi, also from a clone: copy `integrations/pi/dogear.ts` to `~/.pi/agent/extensions/` (see [the extension's README](integrations/pi/README.md)). Don't add Dogear to Pi's `mcp.json` as well: that entry wins, and gets no session id.

## Herdr

`dogear setup` installs the mod when it finds Herdr, and `dogear herdr install` installs it alone. Then open it once on each layout you use:

```
herdr-app do mod.open '{"name":"dogear"}'
```

Or open `Dogear` from the command palette (Cmd+Shift+P on macOS, Ctrl+Shift+P on Linux). Run either command again after upgrading Dogear, and `dogear herdr uninstall` to remove the mod.

A `<n> dogears` button at the top right, beside Files and Changes, counts the focused session's open loops. Click it for a searchable list: Enter pastes a loop into the prompt without sending it, and Cmd+Backspace or its `×` dismisses it. Each loop's ring fills as it waits, turning amber after a day and coral after three. Bind `dogear.toggle` to a key to open the list from the keyboard.

## How it works

The agent records a loop when the conversation moves past a question or idea, and closes it once it's settled. Each agent session has its own ledger: resume the session, in Herdr or out, and its loops come back. A new session starts empty, and can take on what an ended one left (below). A Claude Code session moved to the background takes its loops along, and shows them in the tab you watch it from. Ledgers live under `~/.local/state/dogear`, or `$XDG_STATE_HOME/dogear` if set.

When an agent crashes, the computer restarts or you switch agents, pick up what the ended sessions left in the same workspace. Each git worktree is a workspace of its own.

```
dogear adopt              # take on the last session's loops
dogear adopt --list       # see what's there
dogear adopt 0198c0de     # take on one session's, by the start of its id
dogear adopt --all
dogear adopt --drop       # delete them instead; also takes an id or --all
```

Known gaps:

- After `/clear` in Claude Code, loops stay with the old session until Claude Code restarts.
- Without the `env_vars` line above, Codex doesn't show its loops in Herdr.
- Pi shows its model the tools' descriptions but not the server's instructions, so it may record less.
- `dogear` run in the shell of a Pi started from another agent's shell uses that agent's ledger. The tools use Pi's.
- A Claude Code background job opened with `claude attach` shows its loops in no tab.
- `dogear adopt` can't tell a running session that shows its loops in no Herdr tab from an ended one: check `--list` first.

## Development

```
cargo test
cargo clippy --all-targets -- -D warnings
node --test tests/test_herdr_logic.mjs
```

See [AGENTS.md](AGENTS.md) for CI, releases and evals.

## License

MIT
