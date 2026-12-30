# Dogear for Rex

`dogear.lua` adds a `dogear` action to Rex. It opens a split beside the focused terminal with the open loops of the workspace that terminal is in, through `dogear ui`. Enter pastes the selected loop at the terminal's prompt, without submitting it, and closes the split. `/` searches, `d` dismisses, `u` takes a dismissal back and `q` closes the split.

## Install

Install `dogear` first (see the [main README](../../README.md)). Then copy the file beside Rex's `init.lua`, from a Dogear checkout:

```sh
mkdir -p ~/.config/rex
cp integrations/rex/dogear.lua ~/.config/rex/
```

Load it in `~/.config/rex/init.lua`, and bind a key:

```lua
require("dogear")
rex.bind("shift+cmd+o", "dogear")
```

Rex doesn't watch its config, so check it and reload:

```sh
rex config check
rex config reload
```

With `XDG_CONFIG_HOME` set, both files go in `rex/` there.

The action is also in the command palette, as "Dogear: Open Loops", and runs from a shell with `rex do dogear`. To see every workspace's loops, bind it with an argument:

```lua
rex.bind("shift+alt+cmd+o", "dogear", { all = true })
```

The split runs `dogear` with your login shell's `PATH`, with `~/.local/bin` in front. If it stays open and says `dogear` isn't found, add its directory to `path_prepend` in `dogear.lua`.

## Without the action

`dogear ui` works in any Rex terminal, where Enter copies the loop. `dogear ui --rex-target <block>` pastes it into that block instead, given as `rex block ls` lists it. It runs `rex send`, and finds Rex.app's own `rex` when there's none on your `PATH`.

## Status

`dogear status` finds the session by the Rex block it runs in (`REX_BLOCK`), so in a block where an agent keeps a ledger it prints that session's count, as `3 open · 2d`, and elsewhere the workspace's. Claude Code shows it as its status line once `dogear setup` has run. In a shell, add it to your prompt, as for zsh:

```sh
setopt prompt_subst
RPROMPT='$(dogear status)'
```

Codex passes `REX_BLOCK` on only with the `env_vars` line in the main README.

Checked against Rex 1.0.1 with `rex config check`.
