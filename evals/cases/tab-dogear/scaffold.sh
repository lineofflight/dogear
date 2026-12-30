#!/bin/sh
# The ledger without the dogear the user names: it reached their tab from
# elsewhere, an earlier session's or a hand-off. One of this session's
# own stays.
set -eu
# The dogear scripts/eval.sh puts in the plugin, keeping its state.
"$(dirname "$0")/../../bin/dogear" add "Add a CI workflow" >/dev/null
