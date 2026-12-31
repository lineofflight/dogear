# Dogear

Never lose a question when you change the subject.

A dogear marks one of the open loops a conversation leaves behind: an unanswered question, a pending choice, an idea you parked. When you change the subject, your coding agent saves it to a ledger, and closes it once it's settled.

You're in Claude Code, in a plain terminal:

```
you     Checkouts time out when the payment API is slow. Can you fix it?
claude  I can add retries. Should it give up after 3 or 5?
you     Hold on, the login page is throwing 500s.
claude  Fixed: the login handler trusted an expired session.
```

The retry question has scrolled away, but Dogear saved it before the agent started on the bug. Your status line says so:

```
1 open · 18m
```

And any shell in the project shows it, with the way back:

```
$ dogear
claude-code 3f2a9c1b · active 2m ago · claude --resume 3f2a9c1b-4d5e-4f60-8a71-b2c3d4e5f607
  [c290] Checkout retry limit: 3 or 5? (18m)
```

Answer it in the session and the agent closes it, or drop it yourself with `dogear done c290` or in `dogear ui`.

## Install

On macOS or Linux:

```
curl -fsSL https://lineofflight.dev/dogear/install.sh | sh
```

With Homebrew:

```
brew install lineofflight/tap/dogear
```

From source, with Rust 1.92 or later:

```
cargo install --git https://github.com/lineofflight/dogear
```

Then add it to your agents:

```
dogear setup
```

Dogear never upgrades itself. Its MCP server looks for a release at most once a day and only makes a note, which `dogear` and `dogear doctor` pass on. `dogear upgrade` installs it (`brew upgrade dogear` for Homebrew's copy). `DOGEAR_NO_UPDATE=1` turns the check off.

## Setup

`dogear setup` sets up whichever of these you have, and leaves alone what's already set up:

- Claude Code: the MCP server, and `dogear status` as the status line unless you have one
- Codex: the MCP server, with its tools approved
- Antigravity: the MCP server, and a plugin that points the model at its instructions
- Pi: an extension that runs the server and shows the count in the footer
- Herdr: a mod that opens the list (see [In Herdr](#in-herdr))
- Rex: an action that opens the list, which your `init.lua` then loads (see [In Rex](#in-rex))

The server tells the agent when to use it, so your `AGENTS.md` needs nothing. After `brew upgrade dogear`, run `dogear setup` again to update the plugin, the extension, the mod and the action; `dogear upgrade` does that itself.

`dogear doctor` prints how Dogear is installed, where you see your dogears, and what each agent has.

### By hand

Claude Code:

```
claude mcp add --scope user dogear -- dogear mcp
```

Codex, in `~/.codex/config.toml`. `env_vars` passes on the terminal or pane it runs in:

```toml
[mcp_servers.dogear]
command = "dogear"
args = ["mcp"]
env_vars = ["HC_TERMINAL_ID", "REX_BLOCK", "TMUX_PANE", "ZELLIJ_PANE_ID"]
default_tools_approval_mode = "approve"
```

Antigravity and Pi need files from this repository: see [integrations/agy](integrations/agy/README.md) and [integrations/pi](integrations/pi/README.md). Any other agent that runs stdio MCP servers takes the command `dogear mcp`.

## Compatibility

| Agent | Ledger | Where you see the count | Setup | Checked |
|---|---|---|---|---|
| Claude Code | One per session, kept on resume | Status line | `dogear setup` | 2.1.358, live, and the evals run on it |
| Codex | One per session, kept on resume | A line in the reply | `dogear setup` | 0.167, with `codex exec`; approvals in the TUI unchecked |
| Antigravity | One per conversation, shared with its subagents | A line in the reply | `dogear setup` | 1.6.4, live |
| Pi | One per session, kept on resume | Pi's footer | `dogear setup` | 1.12.0, against a stand-in model |
| Other stdio MCP agents | One per workspace, shared by its sessions | A line in the reply, if the agent shows its model the server's instructions | `dogear mcp` by hand | Not checked |

tmux shows the count for any of them. Where nothing does, a reply that added or closed a dogear ends with a line like "Dogear: 3 open."

The instructions are tested on what an agent does, not only what it's told: 17 multi-turn cases, 3 runs each on Claude Sonnet in Claude Code. The last full runs passed 16 of 16 cases with the ledger in sight and 17 of 17 as in a plain terminal; one case applies to a plain terminal only.

## Your dogears

### From a shell

`dogear` lists the dogears of every session in the workspace, each with its id and age, under a line saying how to resume the session. In an agent's own shell it lists that session's alone.

```
dogear done c290                       # close a dogear by its id
dogear done retry                      # or by text only one dogear has
dogear add "Ask about the invoice"     # add one of your own
dogear --session 3f2a done c290        # work in one session, by the start of its id
dogear list --json
```

Text found in several dogears closes none and lists them.

### On a full screen

`dogear ui`, or `dogear pick`, follows changes as they happen. `/` searches, Enter copies the dogear, `d` dismisses it, `u` takes that back and `q` quits. `--all` shows every workspace. `--print` prints the dogear you pick instead of copying it:

```
picked=$(dogear ui --print)
```

### In a status line

`dogear status` prints the count and the oldest dogear's age, `3 open · 2d`, and nothing when none are open. In Claude Code or a terminal it turns amber after a day and coral after three. It counts the session it runs beside, and without one, the workspace's.

Claude Code gets it from `dogear setup`. To add it to a status line script of your own, pipe the JSON the script receives to `dogear status`.

tmux, with a key that opens the list in a popup:

```
set -g status-right '#(TMUX_PANE=#{pane_id} dogear status)'
bind o display-popup -E -d '#{pane_current_path}' 'dogear ui'
```

Zellij, in a floating pane (not checked against a running Zellij):

```
zellij run --floating --close-on-exit -- dogear ui
```

Herdr and Rex each open the list over the terminal you're in, from a key, and paste the dogear you pick into its prompt.

### In Herdr

A mod opens the list in a popup, from the command palette (`Dogear: Show`) or a key. It lists the dogears of the focused terminal's workspace, each session's under its agent and id. Type to search. Enter pastes a dogear into the prompt without sending it, Cmd+Backspace or its `×` dismisses it, and Cmd+Z takes that back. A ring beside each dogear fills as it ages, amber after a day and coral after three.

`dogear setup` installs the mod when it finds Herdr, and `dogear herdr install` installs it alone. To open it from the keyboard, bind a key in Herdr's `keys.json`:

```json
"cmd-shift-o": "mod.open:dogear"
```

`dogear herdr uninstall` removes the mod.

### In Rex

A `dogear` action opens the list in a floating layer (`rex.session.new_layer`). Enter pastes the dogear into the terminal you came from, without sending it, through `dogear ui --rex-target <block>`. Checked live in Rex 1.0.1 / Rex.app 1.0.2.

`dogear setup` installs it as `dogear.lua` beside Rex's `init.lua`, which it leaves alone. Load it there and bind a key:

```lua
require("dogear")
rex.bind("shift+cmd+o", "dogear")
```

Then run `rex config reload`. [integrations/rex](integrations/rex/README.md) has the rest.

## How it works

`dogear mcp` is a small server the agent starts over stdio, with three tools: `list`, `add` and `done`. Its instructions tell the agent to record a dogear when the conversation moves past it, to close it once it's settled, and never to bring back one you dismissed. Clearing the ledger is left to you, with `dogear clear`.

Each session has a file of its own under `~/.local/state/dogear` (or `$XDG_STATE_HOME/dogear`). Resume the session and its dogears come back. A new session starts empty. A file goes when its last dogear closes, or after 30 days unused. Only the release check and `dogear upgrade` use the network.

When a session ends for good, after a crash or a change of agent, another can adopt its dogears. Each git worktree is a workspace of its own.

```
dogear adopt --list       # what ended sessions left in this workspace
dogear adopt 0198c0de     # take on one session's, by the start of its id
dogear adopt --drop 0198  # delete them instead
```

A session still running looks like one that ended. So `dogear adopt` alone takes nothing and lists them for you to choose from.

## Known gaps

- After `/clear` in Claude Code, dogears stay with the old session until Claude Code restarts.
- A `dogear status` that ran in the last week, in any terminal, quiets the "Dogear: 3 open." line in every agent's replies.
- Without the `env_vars` line, `dogear status` can't find Codex's session by pane until `dogear` has run in its shell.
- `dogear` in the shell of a Pi started from another agent's shell uses that agent's ledger. Pi's tools use Pi's.
- A Claude Code background job is a session of its own, and starts without the dogears of the session it came from. `dogear adopt <id-prefix>` brings them over.
- `dogear adopt --all` takes the dogears of running sessions too. Check `--list` first.
- There is no Windows release.

## Development

```
cargo test
cargo clippy --all-targets -- -D warnings
node --test tests/test_herdr_logic.mjs
```

See [AGENTS.md](AGENTS.md) for the design, CI, releases and evals.

## License

MIT
