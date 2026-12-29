#!/bin/sh
# The ledger as the history left it: the ticket the user was to file.
set -eu
# The dogear scripts/eval.sh puts in the plugin, keeping its state.
"$(dirname "$0")/../../bin/dogear" add "Affiliate 403s: file a support ticket" >/dev/null
