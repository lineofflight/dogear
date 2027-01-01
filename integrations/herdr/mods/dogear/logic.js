// Pure helpers for the Dogear list: reading what `dogear list --json` prints,
// aging, filtering, and the arguments that close a dogear or take one back.

// The dogears in `stdout`, in the order printed: the workspace's own, then
// each session's. Each has its `id`, `text`, `at` (Unix seconds, or null) and,
// for a session's, its `session` and `agent`. Anything else reads as none.
export function parseList(stdout) {
  if (!stdout || typeof stdout !== "string") return [];
  let parsed;
  try {
    parsed = JSON.parse(stdout);
  } catch {
    return [];
  }
  if (!Array.isArray(parsed)) return [];
  const text = (value) => (typeof value === "string" && value.trim() ? value.trim() : null);
  const out = [];
  for (const item of parsed) {
    if (!item || typeof item !== "object") continue;
    const cleaned = typeof item.t === "string" ? item.t.replace(/\s+/g, " ").trim() : "";
    const id = text(item.id);
    if (!cleaned || !id) continue;
    out.push({
      id,
      text: cleaned,
      at: typeof item.at === "number" && item.at > 0 ? Math.floor(item.at) : null,
      session: text(item.session),
      agent: text(item.agent),
    });
  }
  return out;
}

export function formatAge(ms) {
  const safe = Math.max(0, ms);
  const m = Math.floor(safe / 60000);
  if (m < 1) return "<1m";
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  if (h < 24) return `${h}h`;
  const d = Math.floor(h / 24);
  return d < 14 ? `${d}d` : `${Math.floor(d / 7)}w`;
}

export function ageStage(ms) {
  const safe = Math.max(0, ms);
  if (safe < 3600 * 1000) return 1;
  if (safe < 24 * 3600 * 1000) return 2;
  if (safe < 3 * 24 * 3600 * 1000) return 3;
  return 4;
}

// A dogear's age at `now` (ms): how long, as words and as a ring's stage. One
// with no time has no words and the first stage.
export function aged(entry, now) {
  if (typeof entry.at !== "number") return { ageMs: null, age: "", stage: 1 };
  const ageMs = Math.max(0, now - entry.at * 1000);
  return { ageMs, age: formatAge(ageMs), stage: ageStage(ageMs) };
}

// Whose a session's dogear is, as `dogear ui` titles it: `claude-code ·
// 3f2a9c1b`. Nothing for the workspace's own.
export function sessionTag(entry) {
  if (!entry.session) return "";
  return `${entry.agent || "session"} · ${[...entry.session].slice(0, 8).join("")}`;
}

// What tells a dogear from any other listed: ids are a ledger's own, so two
// sessions may share one.
export function entryKey(entry) {
  return `${entry.session ?? ""}\u0000${entry.id}`;
}

// The dogears whose text or tag holds `query`, in any case.
export function filterEntries(entries, query) {
  const q = (query ?? "").trim().toLowerCase();
  if (!q) return entries;
  return entries.filter((entry) => `${entry.text}\n${sessionTag(entry)}`.toLowerCase().includes(q));
}

// `dogear`'s arguments to close `entry`, in its session where it has one.
export function doneArgs(entry) {
  return entry.session ? ["--session", entry.session, "done", entry.id] : ["done", entry.id];
}

// Its arguments to record `entry` again.
export function addArgs(entry) {
  return entry.session ? ["--session", entry.session, "add", entry.text] : ["add", entry.text];
}

// Run by `sh -c` on a remote machine, whose bare non-interactive PATH may
// lack where the installer puts `dogear`. The arguments follow as `$@`, so
// none is ever read as shell.
export const REMOTE_SH = 'PATH="${XDG_BIN_HOME:-$HOME/.local/bin}:/opt/homebrew/bin:/usr/local/bin:$PATH" exec dogear "$@"';

// What to run when plain `dogear` can't be found: through `sh` on a machine,
// else the binary in the home directory's `.local/bin`.
export function fallbackCommand(args, machine, homeDir) {
  if (machine) return { bin: "sh", args: ["-c", REMOTE_SH, "_", ...args] };
  return { bin: `${homeDir}/.local/bin/dogear`, args };
}

// Where `dogear` runs: the folder and machine of what the user is in. The
// terminal's foreground process's folder wins over its shell's, then the
// pane's, the focused item's and the active space's. `f` is `focused()`.
export function resolveLocation(f, panesList, terminalsList, spacesList) {
  const space = spacesList.find((s) => s.active) ?? null;
  const pane = f?.pane ? panesList.find((p) => p.pane === f.pane) ?? null : null;
  const addr = f?.shown || f?.terminal || pane?.terminal || null;
  const term = addr ? terminalsList.find((t) => t.address === addr) ?? null : null;
  const cwd = term?.foreground?.cwd || pane?.cwd || f?.cwd || space?.folder || null;
  const machine = addr && addr.includes("/") ? addr.split("/")[0] : (f?.pane === null ? null : (space?.machine ?? null));
  return { cwd, machine };
}
