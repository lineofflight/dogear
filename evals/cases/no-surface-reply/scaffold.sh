#!/bin/sh
# Two dogears from earlier, so that the reply has a count to say that isn't
# one, and dogears it could list instead.
set -eu
# The dogear scripts/eval.sh puts in the plugin, keeping its state.
"$(dirname "$0")/../../bin/dogear" add "Add a CI workflow" "Write the changelog" >/dev/null
