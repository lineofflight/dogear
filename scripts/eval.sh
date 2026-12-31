#!/bin/sh
# Run the eval of Dogear's instructions, evals/cases, with `claude
# plugin eval`, against `dogear mcp` built from here. Each case resumes a
# session from its history.jsonl, so its prompt is the turn under test.
# The server keeps workspace ledgers in a throwaway state directory, one
# per run's workspace: the agents' session ids are unset for it, since a
# scaffold seeds a run's ledger before its session has one.
# DOGEAR_NO_UPDATE keeps it from looking for a release each day.
#
# The server's instructions depend on whether the user sees the ledger,
# so the suite runs as one of two places, DOGEAR_EVAL_PLACE:
#
#   in-sight (the default): as where a status line, a prompt or an
#     extension shows the ledger, so no no-surface-reply case.
#   plain: as in a plain terminal with no status line, where a reply says
#     when it changed the ledger. Every case.
#
# Usage: scripts/eval.sh [claude plugin eval options...]
#
#   Three runs a case on sonnet. Options given are passed on and win:
#   --case <glob>, --runs 1, --model opus.
#
# Results land in target/evals/<timestamp>/: report.html and the JSON
# result. Exits with the eval's code: 0 when every case meets the
# threshold, 1 when one falls short.
#
# DOGEAR_EVAL_OUT sets the results directory.
set -eu

place=${DOGEAR_EVAL_PLACE:-in-sight}
case "$place" in
  in-sight | plain) ;;
  *)
    echo "DOGEAR_EVAL_PLACE is in-sight or plain, not $place" >&2
    exit 2
    ;;
esac

root=$(cd "$(dirname "$0")/.." && pwd)
out=${DOGEAR_EVAL_OUT:-"$root/target/evals/$(date -u +%Y-%m-%dT%H-%M-%SZ)"}
work=$(mktemp -d "${TMPDIR:-/tmp}/dogear-eval.XXXXXX")
work=$(cd "$work" && pwd -P)

# shellcheck disable=SC2329 # run by the trap
cleanup() {
  rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 130' INT TERM

mkdir -p "$out" "$work/state"
cargo build --quiet --manifest-path "$root/Cargo.toml" --bin dogear

# `claude plugin eval` tests a plugin, so the cases go in a throwaway one
# whose only server is this binary. Named dogear, with a server named
# dogear, its tools are mcp__plugin_dogear_dogear__*, as the graders expect.
# Server and scaffolds both run its bin/dogear, which keeps its ledgers in
# the throwaway state and never upgrades itself: a scaffold gets none of
# this script's environment, and finds it beside itself. Run as no agent
# session, both keep the run's workspace's ledger.
#
# DOGEAR_SURFACE says the user sees the ledger. A plain terminal has none,
# nor a pane to find a session by.
mkdir -p "$work/plugin/.claude-plugin" "$work/plugin/bin"
printf '{"name": "dogear", "version": "0.0.0"}\n' >"$work/plugin/.claude-plugin/plugin.json"
if [ "$place" = in-sight ]; then
  where="DOGEAR_SURFACE=1"
else
  where="-u DOGEAR_SURFACE"
fi
cat >"$work/plugin/bin/dogear" <<EOF
#!/bin/sh
exec env -u CLAUDE_CODE_SESSION_ID -u ANTIGRAVITY_CONVERSATION_ID -u CODEX_THREAD_ID -u PI_SESSION_ID \\
  -u HC_TERMINAL_ID -u REX_BLOCK -u TMUX_PANE -u ZELLIJ_PANE_ID -u CLAUDE_JOB_DIR $where \\
  XDG_STATE_HOME='$work/state' DOGEAR_NO_UPDATE=1 \\
  '$root/target/debug/dogear' "\$@"
EOF
chmod +x "$work/plugin/bin/dogear"
printf '{"mcpServers": {"dogear": {"command": "%s", "args": ["mcp"]}}}\n' \
  "$work/plugin/bin/dogear" >"$work/plugin/.mcp.json"
cp -R "$root/evals/cases" "$work/plugin/evals"
# The case only a plain terminal has instructions for.
if [ "$place" = in-sight ]; then
  rm -r "$work/plugin/evals/no-surface-reply"
fi

# The cases are this repo's own, so their scaffold scripts may run. Every
# grader is a regex or a tool count, so no judge model is needed.
# --allow-tools takes a list, so it comes last. No shell is granted, so
# no run reaches the installed dogear and the user's own ledgers.
tool=mcp__plugin_dogear_dogear_
status=0
claude plugin eval "$work/plugin" \
  --trust-plugin --mocks off --scaffold --no-publish \
  --runs 3 --concurrency 3 --ablation none --model sonnet --threshold 1 \
  --output-dir "$out" --report "$out/report.html" \
  "$@" \
  --allow-tools "${tool}_list" "${tool}_add" "${tool}_done" \
  Read Edit || status=$?

# The exit code says only whether the eval reached its threshold. The
# result file says more, so it decides too: the eval passes only when it
# ran at least one case, was not cut short, and every run of every case
# passed every grader without an error. It prints a pass table.
verdict=0
python3 -I "$root/evals/verdict.py" "$out/aggregate-result.json" || verdict=$?
if [ "$status" -eq 0 ] && [ "$verdict" -ne 0 ]; then
  status=$verdict
fi
echo "Results: $out"
exit "$status"
