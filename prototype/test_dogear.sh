#!/usr/bin/env bash
set -euo pipefail

BIN="$(cd "$(dirname "$0")" && pwd)/dogear"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

export HOME="$TMP"
unset XDG_STATE_HOME

fail() {
  echo "FAIL: $1" >&2
  exit 1
}

# The texts of the dogears `list --json` prints, as a JSON array. The binary
# prints each dogear as an object, with its id and when it was added.
texts() {
  "$BIN" list --json | python3 -c '
import json, sys
print(json.dumps([entry["t"] for entry in json.load(sys.stdin)], ensure_ascii=False))'
}

# A list as the prototype printed it: the binary puts each dogear's id
# after its number, and its age after its text.
numbered() {
  "$BIN" list | sed -E 's/^([0-9]+\. )\[[0-9a-f]{4}\] /\1/; s/ \((now|[0-9]+[mhd])\)$//'
}

# 1. Outside Herdr it lists the workspace's own, empty
set +e
err_out="$(env -u HC_TERMINAL_ID "$BIN" list 2>&1)"
rc=$?
set -e
[[ "$rc" -eq 0 && -z "$err_out" ]] || fail "expected an empty list without HC_TERMINAL_ID, got $rc ($err_out)"

# Inside Herdr it keeps the same ledger: the terminal only names a pane.
export HC_TERMINAL_ID="t8k"

# 2. Empty list outputs nothing, --json outputs []
[[ "$("$BIN" list)" == "" ]] || fail "expected empty list stdout"
[[ "$("$BIN" list --json)" == "[]" ]] || fail "expected [] for empty --json"

# 3. Add items with quotes, =, unicode, and newlines; deduplicate case-insensitively
"$BIN" add "Download Hans's homework?" >/dev/null
"$BIN" add 'Positioning: tier=paid, "pro", Raphaëlstraat #1265' >/dev/null
"$BIN" add "download hans's homework?" >/dev/null
"$BIN" add $'Line one\n  line two  ' >/dev/null

json_out="$(texts)"
python3 - "$json_out" <<'PY'
import json, sys
items = json.loads(sys.argv[1])
expected = [
    "Download Hans's homework?",
    'Positioning: tier=paid, "pro", Raphaëlstraat #1265',
    "Line one line two",
]
assert items == expected, f"got {items!r}, expected {expected!r}"
PY

list_out="$(numbered)"
[[ "$list_out" == *"1. Download Hans's homework?"* ]] || fail "missing item 1 in list: $list_out"
[[ "$list_out" == *"2. Positioning: tier=paid, \"pro\", Raphaëlstraat #1265"* ]] || fail "missing item 2 in list"
[[ "$list_out" == *"3. Line one line two"* ]] || fail "missing item 3 in list"

# 4. Done by 1-based index
"$BIN" done 1 >/dev/null
python3 - "$(texts)" <<'PY'
import json, sys
items = json.loads(sys.argv[1])
assert len(items) == 2 and items[0].startswith("Positioning:"), items
PY

# 5. Done by case-insensitive substring
"$BIN" done "raphaëlstraat" >/dev/null
[[ "$(texts)" == '["Line one line two"]' ]] || fail "substring done failed"

# 6. Removing last item leaves an empty ledger
"$BIN" done 1 >/dev/null
[[ "$("$BIN" list --json)" == "[]" ]] || fail "expected [] once the last item is done"

# 7. clear
"$BIN" add "One" "Two" >/dev/null
"$BIN" clear >/dev/null
[[ "$("$BIN" list --json)" == "[]" ]] || fail "clear left dogears"

echo "PASS: all dogear CLI tests passed"
