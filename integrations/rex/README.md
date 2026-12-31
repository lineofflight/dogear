# Dogear for Rex

`dogear.lua` adds a `dogear` action to Rex. It opens a floating layer over the window with the dogears of the workspace that terminal is in, through `dogear ui`. Enter pastes the selected dogear at the terminal's prompt, without submitting it, and closes the floating layer. `/` searches, `d` dismisses, `u` takes a dismissal back and `q` closes the floating layer.

## Install

Install `dogear` first (see the [main README](../../README.md)). Then `dogear setup` puts `dogear.lua` beside Rex's `init.lua`, in `~/.config/rex` unless `REX_CONFIG` or `XDG_CONFIG_HOME` says otherwise, and `dogear upgrade` keeps it current. Neither touches `init.lua`.

Load it in `init.lua`, and bind a key:

```lua
require("dogear")
rex.bind("shift+cmd+o", "dogear")
```

Rex doesn't watch its config, so check it and reload:

```sh
rex config check
rex config reload
```

`dogear doctor` says whether the action is installed and `init.lua` loads it.

To install it by hand instead, from a Dogear checkout:

```sh
mkdir -p ~/.config/rex
cp integrations/rex/dogear.lua ~/.config/rex/
```

`dogear setup` and upgrades overwrite the file, but leave a symlink alone.

The action is also in the command palette, as "Show dogears", and runs from a shell with `rex do dogear`. To see every workspace's dogears, bind it with an argument:

```lua
rex.bind("shift+alt+cmd+o", "dogear", { all = true })
```

The floating pane runs `dogear` with your login shell's `PATH`, with `~/.local/bin` in front. If it stays open and says `dogear` isn't found, add its directory to `path_prepend` in a copy of `dogear.lua` kept elsewhere, and link that in, so an upgrade doesn't overwrite it.

## Without the action

`dogear ui` works in any Rex terminal, where Enter copies the dogear. `dogear ui --rex-target <block>` pastes it into that block instead, given as `rex block ls` lists it. It runs `rex send`, and finds Rex.app's own `rex` when there's none on your `PATH`.

## Status

`dogear status` finds the session by the Rex block it runs in (`REX_BLOCK`), so in a block where an agent keeps a ledger it prints that session's count, as `3 open · 2d`, and elsewhere the workspace's. Claude Code shows it as its status line once `dogear setup` has run. In a shell, add it to your prompt, as for zsh:

```sh
setopt prompt_subst
RPROMPT='$(dogear status)'
```

Codex passes `REX_BLOCK` on only with the `env_vars` line in the main README.

Checked live in Rex 1.0.1 / Rex.app 1.0.2.
