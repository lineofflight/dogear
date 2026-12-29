#!/bin/sh
# Install the Dogear mod into Herdr from this checkout: the mod's runtime
# files to $HERDR_APP_HOME/mods/dogear, then check the mod with herdr-app.
# It needs no layout of its own: it shows on whichever layout it is opened
# on, stock main included.
#
# HERDR_APP_HOME  Herdr's home (default: ~/.config/herdr-app)
# HERDR_APP_BIN   the herdr-app that checks the mod (default: the one on
#                 PATH; with none, the check is skipped)
set -eu

src=$(cd "$(dirname "$0")" && pwd)
home=${HERDR_APP_HOME:-$HOME/.config/herdr-app}
mod=$home/mods/dogear

# A symlink here is most likely a checkout linked in for development:
# copying through it would write over the checkout's own files.
if [ -L "$mod" ]; then
  echo "herdr install: $mod is a symlink, so it is left alone. Remove it to install a copy." >&2
  exit 1
fi

mkdir -p "$mod"
cp "$src/mods/dogear/main.js" "$src/mods/dogear/logic.js" "$src/mods/dogear/mod.json" \
  "$src"/mods/dogear/*.svg "$mod/"

bin=${HERDR_APP_BIN:-$(command -v herdr-app || true)}
if [ -n "$bin" ]; then
  "$bin" check "$mod"
else
  echo "herdr-app not found, so the mod was not checked."
fi

echo "Installed the Dogear mod to $home."
echo "Open it once on each layout you use: herdr-app do mod.open '{\"name\":\"dogear\"}'"
echo "(or Dogear in the command palette, Cmd+Shift+P on macOS, Ctrl+Shift+P on Linux). It comes back with that layout from then on."
